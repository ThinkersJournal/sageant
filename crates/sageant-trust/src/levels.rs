// SPDX-License-Identifier: MIT OR Apache-2.0
//! The level a claim earns (`docs/DESIGN-WORTH-AND-TRUST.md` 4.5 item 2): low, doubtful, unproven, corroborated,
//! well-corroborated, or `unrated` when there is too little evidence to say. Derived from the claim's source record and
//! the independent evidence the mapper passed on; pure, with the time given by the caller.
//!
//! The thresholds are the note's proposals, held in [`Policy`] so the owner can change them. A source's prior is a
//! starting point: it can reach `unproven` and no further, so only independent corroboration reaches `corroborated`.

use std::collections::BTreeSet;

use epistemologicant_credence::Credence;
use epistemologicant_record::{EpError, Params, SourceRecord};

use crate::{Item, MappedClaim};

/// How far a claim is believed, from its sources and its independent evidence. `Unrated` is outside the order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Level {
    /// Too little evidence to say; returned instead of a guess.
    Unrated,
    /// Independently contradicted more than once and not matched by support.
    Low,
    /// Contradicted, disputed, or from a source with a poor record.
    Doubtful,
    /// A source's own standing and nothing independent.
    Unproven,
    /// Supported by at least one independent source.
    Corroborated,
    /// Supported by several independent sources.
    WellCorroborated,
}

impl Level {
    /// Position in the order (`low` is 0), or `None` for `Unrated`.
    #[must_use]
    pub fn rank(self) -> Option<u8> {
        match self {
            Self::Unrated => None,
            Self::Low => Some(0),
            Self::Doubtful => Some(1),
            Self::Unproven => Some(2),
            Self::Corroborated => Some(3),
            Self::WellCorroborated => Some(4),
        }
    }

    /// The name shown to people.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Unrated => "unrated",
            Self::Low => "low",
            Self::Doubtful => "doubtful",
            Self::Unproven => "unproven",
            Self::Corroborated => "corroborated",
            Self::WellCorroborated => "well-corroborated",
        }
    }
}

/// The starting values (changeable by the owner at any time).
#[derive(Debug, Clone)]
pub struct Policy {
    params: Params,
    configured: BTreeSet<String>,
    well: usize,
}

impl Policy {
    /// The note's proposal: baseline 0.5 worth 4 observations, a half-life of 180 days in milliseconds, three
    /// independent supporters for `well-corroborated`, and no configured sources.
    ///
    /// # Panics
    /// Never: the values are valid.
    #[must_use]
    pub fn proposed() -> Self {
        Self {
            params: Params::new(0.5, 4.0, 180 * 24 * 3_600 * 1_000).expect("valid proposal"),
            configured: BTreeSet::new(),
            well: 3,
        }
    }

    /// Give `source` (`<origin>/<source text>`) the day-one prior: one extra supported observation while it has no
    /// record of its own. Never earned, and gone as soon as the source has a record.
    #[must_use]
    pub fn with_configured(mut self, source: &str) -> Self {
        self.configured.insert(source.to_owned());
        self
    }

    /// The parameters for the [`SourceRecord`] the caller keeps.
    #[must_use]
    pub fn params(&self) -> Params {
        self.params
    }
}

/// A level and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Rating {
    level: Level,
    reasons: Vec<String>,
    supporters: usize,
    contradictors: usize,
}

impl Rating {
    /// The level.
    #[must_use]
    pub fn level(&self) -> Level {
        self.level
    }
    /// The reasons, in words, never content.
    #[must_use]
    pub fn reasons(&self) -> &[String] {
        &self.reasons
    }
    /// How many independent pieces of support counted.
    #[must_use]
    pub fn independent_supporters(&self) -> usize {
        self.supporters
    }
    /// This rating as a snapshot of `version` of `id`, ready for a [`TrustStore`](sageant::TrustStore).
    ///
    /// # Errors
    /// Whatever [`TrustSnapshot::new`](sageant::TrustSnapshot::new) refuses, such as version 0.
    pub fn snapshot(
        &self,
        id: &sageant::ChunkId,
        version: u32,
        computed_at: sageant::Timestamp,
    ) -> Result<sageant::TrustSnapshot, sageant::Error> {
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        sageant::TrustSnapshot::new(
            id,
            version,
            self.level.name(),
            count(self.supporters),
            count(self.contradictors),
            &self.reasons,
            computed_at,
        )
    }
    /// How many independent contradictions counted.
    #[must_use]
    pub fn independent_contradictors(&self) -> usize {
        self.contradictors
    }
}

/// Independent evidence among `items`, as a count; anything from the claim's own source (or otherwise not
/// independent of the claim) counts nothing and is named in `reasons`.
fn independent(
    mapped: &MappedClaim,
    items: &[Item],
    what: &str,
    reasons: &mut Vec<String>,
) -> Result<usize, EpError> {
    let claim = Item::Chunk(mapped.claim().clone());
    let mut kept = Vec::new();
    for it in items {
        if mapped.graph().independent(&claim, it)?.value {
            kept.push(it.clone());
        } else {
            reasons.push(format!(
                "a {what} from the claim's own source or derivation counts nothing"
            ));
        }
    }
    if kept.is_empty() {
        return Ok(0);
    }
    Ok(mapped.graph().corroborate(&kept)?.value.independent_count())
}

/// Derive the level of `mapped` as of `now`. `record` holds the observed outcomes of sources; the claim's own source
/// is rated overall.
///
/// # Errors
/// Whatever the evidence tool refuses, such as an observation dated after `now`.
pub fn derive_level(
    policy: &Policy,
    record: &SourceRecord<String, String>,
    mapped: &MappedClaim,
    now: i64,
) -> Result<Rating, EpError> {
    let mut reasons = Vec::new();
    let sup = independent(mapped, mapped.supporters(), "supporter", &mut reasons)?;
    let con = independent(
        mapped,
        mapped.contradictors(),
        "contradiction",
        &mut reasons,
    )?;
    let verdict = record.reliability(&mapped.source().to_owned(), &"overall".to_owned(), now)?;
    let observed = verdict
        .reasons
        .iter()
        .all(|r| r.rule != "record.baseline-only");
    let Credence::Point(p) = verdict.value else {
        unreachable!("the record gives a point")
    };
    let mut configured = false;
    if !observed && policy.configured.contains(mapped.source()) {
        configured = true;
        reasons.push("source has the owner's configured day-one prior".to_owned());
    } else if observed {
        reasons.push(format!("source's earned reliability is {p:.2}"));
    }
    reasons.push(format!(
        "{sup} independent supporter(s), {con} independent contradiction(s)"
    ));
    let poor = observed && p < 0.5;
    let standing = if configured || (observed && !poor) {
        Some(Level::Unproven)
    } else if poor {
        Some(Level::Doubtful)
    } else {
        None
    };
    let level = if con > sup {
        if con >= 2 {
            Level::Low
        } else {
            Level::Doubtful
        }
    } else if con > 0 && con == sup {
        Level::Doubtful
    } else if sup > 0 {
        let by_support = if sup >= policy.well {
            Level::WellCorroborated
        } else {
            Level::Corroborated
        };
        if con > 0 || poor {
            Level::Unproven
        } else {
            by_support
        }
    } else {
        standing.unwrap_or(Level::Unrated)
    };
    if level == Level::Unrated {
        reasons.push("too little evidence to rate".to_owned());
    }
    Ok(Rating {
        level,
        reasons,
        supporters: sup,
        contradictors: con,
    })
}
