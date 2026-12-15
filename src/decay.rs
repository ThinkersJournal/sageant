// SPDX-License-Identifier: MIT OR Apache-2.0
//! Adaptive decay (ROADMAP X2, docs/DESIGN-WORTH-AND-TRUST.md section 3): owner pins, per-collection budgets and the
//! [`DecayMaintainer`].
//!
//! The maintainer only ever **archives**: nothing it does is irreversible, and it never forgets or purges. It touches
//! only a collection the owner gave a budget, and never a pinned chunk. Pins and budgets are the owner's settings:
//! they are not part of [`Writer`](crate::Writer), are not audited, and the MCP server offers no way to change them.
//!
//! Fill is the bytes of current, active text in the collection against its budget. Above `mark` percent (default 75) a
//! pass plans archives, lowest worth first, until fill is at `target` percent (default 65); above `emergency` percent
//! (default 95) the report says so and the same pass applies. A plan is made from a moment in time: a pin set between
//! planning and applying does not protect the chunk, so apply a plan at once.

use std::collections::BTreeSet;

use crate::Error;
use crate::maintain::{Change, Maintainer, Plan, Step, Why};
use crate::model::{Chunk, ChunkId, LinkKind, Status, Timestamp};
use crate::reader::{Filter, Reader};
use crate::worth::{WorthParams, worth_of};

/// The owner's pins and budgets.
pub trait DecayStore {
    /// Set the budget of `collection` in bytes of active text, or remove it with `None`.
    ///
    /// # Errors
    /// `Invalid("budget")` for zero; `PinCap` if what is already pinned there would be over half of it; `Backend`.
    fn set_budget(&mut self, collection: &str, bytes: Option<u64>) -> Result<(), Error>;
    /// The budget of `collection`, if it has one.
    ///
    /// # Errors
    /// `Corrupt` or `Backend`.
    fn budget(&self, collection: &str) -> Result<Option<u64>, Error>;
    /// Every budget, ordered by collection.
    ///
    /// # Errors
    /// `Corrupt` or `Backend`.
    fn budgets(&self) -> Result<Vec<(String, u64)>, Error>;
    /// Keep `id` out of every decay plan. Pinning a pinned chunk changes nothing.
    ///
    /// # Errors
    /// `NotFound` or `Forgotten`; `PinCap` if the pinned bytes of its collection would be over half its budget;
    /// `Backend`.
    fn pin(&mut self, id: &ChunkId) -> Result<(), Error>;
    /// Remove a pin. Unpinning a chunk that is not pinned changes nothing.
    ///
    /// # Errors
    /// `NotFound` or `Forgotten`; `Backend`.
    fn unpin(&mut self, id: &ChunkId) -> Result<(), Error>;
    /// Every pinned chunk.
    ///
    /// # Errors
    /// `Corrupt` or `Backend`.
    fn pins(&self) -> Result<BTreeSet<ChunkId>, Error>;
}

/// The bytes of current text of the pinned chunks of `collection`, archived ones included. For stores, to hold the
/// pin cap.
///
/// # Errors
/// Whatever the reader reports.
pub fn pinned_bytes(
    reader: &dyn Reader,
    pins: &BTreeSet<ChunkId>,
    collection: &str,
) -> Result<u64, Error> {
    let mut total = 0u64;
    for id in pins {
        let chunk = reader.get(id)?;
        if chunk.collection() == collection {
            total = total.saturating_add(size(&chunk));
        }
    }
    Ok(total)
}

/// Refuse `pinned` bytes over half of `budget`.
///
/// # Errors
/// `PinCap`.
pub fn check_pin_cap(pinned: u64, budget: u64) -> Result<(), Error> {
    let cap = budget / 2;
    if pinned > cap {
        return Err(Error::PinCap { pinned, cap });
    }
    Ok(())
}

fn size(chunk: &Chunk) -> u64 {
    u64::try_from(chunk.content().len()).unwrap_or(u64::MAX)
}

/// The marks and tunables of a pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecayParams {
    mark: u8,
    target: u8,
    emergency: u8,
    worth: WorthParams,
    inflow_window: u64,
}

/// A day in milliseconds, times 30: the default worth half-life, for callers that keep time in milliseconds.
const DEFAULT_HALF_LIFE: u64 = 30 * 86_400_000;

impl Default for DecayParams {
    fn default() -> Self {
        Self {
            mark: 75,
            target: 65,
            emergency: 95,
            worth: WorthParams::new(DEFAULT_HALF_LIFE),
            inflow_window: 0,
        }
    }
}

impl DecayParams {
    /// Percent marks: a pass starts above `mark`, archives down to `target`, and is an emergency above `emergency`.
    ///
    /// # Errors
    /// `Invalid("decay marks")` unless `0 < target < mark < emergency < 100`. A target at its mark would let a store
    /// flap between states.
    pub fn new(mark: u8, target: u8, emergency: u8) -> Result<Self, Error> {
        if target == 0 || target >= mark || mark >= emergency || emergency >= 100 {
            return Err(Error::Invalid("decay marks"));
        }
        Ok(Self {
            mark,
            target,
            emergency,
            ..Self::default()
        })
    }

    /// How worth is computed. The default half-life is 30 days in milliseconds.
    #[must_use]
    pub fn with_worth(mut self, worth: WorthParams) -> Self {
        self.worth = worth;
        self
    }

    /// How worth is computed in a pass.
    #[must_use]
    pub fn worth(&self) -> WorthParams {
        self.worth
    }

    /// Count the bytes created within `window` (caller's time) and, in a pass, leave room for as much again. Zero,
    /// the default, turns this off.
    #[must_use]
    pub fn with_inflow_window(mut self, window: u64) -> Self {
        self.inflow_window = window;
        self
    }
}

/// Where a collection stands against its budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Regime {
    /// At or under the mark: nothing is planned.
    Comfortable,
    /// Over the mark.
    Pressured,
    /// Over the emergency mark.
    Emergency,
}

/// The numbers a pass used and the plan it made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecayReport {
    regime: Regime,
    budget: u64,
    active_bytes: u64,
    pinned_bytes: u64,
    inflow_bytes: u64,
    target_bytes: u64,
    bytes_after: u64,
    plan: Plan,
}

impl DecayReport {
    /// Where the collection stands.
    #[must_use]
    pub fn regime(&self) -> Regime {
        self.regime
    }
    /// The collection's budget in bytes.
    #[must_use]
    pub fn budget(&self) -> u64 {
        self.budget
    }
    /// Bytes of current active text before the plan.
    #[must_use]
    pub fn active_bytes(&self) -> u64 {
        self.active_bytes
    }
    /// Bytes of pinned text in the collection.
    #[must_use]
    pub fn pinned_bytes(&self) -> u64 {
        self.pinned_bytes
    }
    /// Bytes created within the inflow window (zero when it is off).
    #[must_use]
    pub fn inflow_bytes(&self) -> u64 {
        self.inflow_bytes
    }
    /// Bytes a pass archives down to.
    #[must_use]
    pub fn target_bytes(&self) -> u64 {
        self.target_bytes
    }
    /// Bytes of active text once the plan is applied. Above the target when pins and dependencies leave nothing more
    /// to archive.
    #[must_use]
    pub fn bytes_after(&self) -> u64 {
        self.bytes_after
    }
    /// The archives, in order.
    #[must_use]
    pub fn plan(&self) -> &Plan {
        &self.plan
    }
}

/// Plans archives that bring one collection back under its marks. See the module documentation.
#[derive(Debug, Clone)]
pub struct DecayMaintainer {
    collection: String,
    budget: u64,
    pins: BTreeSet<ChunkId>,
    params: DecayParams,
    now: Timestamp,
}

struct Candidate {
    worth_bp: u32,
    created_at: Timestamp,
    id: ChunkId,
    bytes: u64,
}

impl DecayMaintainer {
    /// A maintainer for `collection` as it is set up in `store` at time `now`, or `None` if it has no budget.
    ///
    /// # Errors
    /// Whatever the store reports.
    pub fn load(
        store: &dyn DecayStore,
        collection: &str,
        params: DecayParams,
        now: Timestamp,
    ) -> Result<Option<Self>, Error> {
        let Some(budget) = store.budget(collection)? else {
            return Ok(None);
        };
        Ok(Some(Self {
            collection: collection.to_owned(),
            budget,
            pins: store.pins()?,
            params,
            now,
        }))
    }

    /// The numbers and the plan. Reads only.
    ///
    /// # Errors
    /// Whatever the reader reports.
    pub fn report(&self, reader: &dyn Reader) -> Result<DecayReport, Error> {
        let window_start = self.now.0.saturating_sub(self.params.inflow_window);
        let (mut active, mut inflow) = (0u64, 0u64);
        let mut candidates = Vec::new();
        for r in reader.list(&Filter::new().collection(&self.collection))? {
            let chunk = reader.get(&r.id)?;
            let bytes = size(&chunk);
            active = active.saturating_add(bytes);
            if self.params.inflow_window > 0 && chunk.created_at().0 >= window_start {
                inflow = inflow.saturating_add(bytes);
            }
            if !self.pins.contains(&r.id) {
                let worth = worth_of(reader, &r.id, self.now, &self.params.worth)?;
                candidates.push(Candidate {
                    worth_bp: worth.score_bp(),
                    created_at: chunk.created_at(),
                    id: r.id,
                    bytes,
                });
            }
        }
        candidates.sort_by(|a, b| {
            (a.worth_bp, a.created_at, &a.id).cmp(&(b.worth_bp, b.created_at, &b.id))
        });

        let over = |mark: u8| u128::from(active) * 100 > u128::from(self.budget) * u128::from(mark);
        let regime = if over(self.params.emergency) {
            Regime::Emergency
        } else if over(self.params.mark) {
            Regime::Pressured
        } else {
            Regime::Comfortable
        };
        let at_target = u128::from(self.budget) * u128::from(self.params.target) / 100;
        let target_bytes = u64::try_from(at_target)
            .unwrap_or(u64::MAX)
            .min(self.budget.saturating_sub(inflow));
        let fill_percent = u32::try_from(u128::from(active) * 100 / u128::from(self.budget.max(1)))
            .unwrap_or(u32::MAX);

        let mut after = active;
        let mut planned = BTreeSet::new();
        let mut steps = Vec::new();
        while regime != Regime::Comfortable && after > target_bytes {
            // The lowest-worth chunk nothing active depends on; archiving it may free the next.
            let mut next = None;
            for c in &candidates {
                if !planned.contains(&c.id) && !depended_on(reader, &c.id, &planned)? {
                    next = Some(c);
                    break;
                }
            }
            let Some(c) = next else { break };
            after = after.saturating_sub(c.bytes);
            planned.insert(c.id.clone());
            steps.push(Step::new(
                Change::Archive { id: c.id.clone() },
                Why::Decay {
                    worth_bp: c.worth_bp,
                    fill_percent,
                },
            ));
        }
        Ok(DecayReport {
            regime,
            budget: self.budget,
            active_bytes: active,
            pinned_bytes: pinned_bytes(reader, &self.pins, &self.collection)?,
            inflow_bytes: inflow,
            target_bytes,
            bytes_after: after,
            plan: Plan::new(steps),
        })
    }
}

/// Whether an active chunk that is not itself planned is `part-of` or `derived-from` `id`.
fn depended_on(
    reader: &dyn Reader,
    id: &ChunkId,
    planned: &BTreeSet<ChunkId>,
) -> Result<bool, Error> {
    for link in reader.links_to(id)? {
        if !matches!(link.kind(), LinkKind::PartOf | LinkKind::DerivedFrom)
            || planned.contains(link.from())
        {
            continue;
        }
        match reader.get(link.from()) {
            Ok(c) if c.status() == Status::Active => return Ok(true),
            Ok(_) | Err(Error::NotFound | Error::Forgotten) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}

impl Maintainer for DecayMaintainer {
    fn plan(&self, reader: &dyn Reader) -> Result<Plan, Error> {
        Ok(self.report(reader)?.plan)
    }
}
