// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stored trust (ROADMAP X3, `docs/DESIGN-WORTH-AND-TRUST.md` 4.2): a snapshot of the level a chunk version earned,
//! filed against `(chunk id, version, model id)` like a worth snapshot. It holds a level name, two counts and a few
//! reasons in sageant's own words: never the chunk's content and never another graph's text. It is derived and
//! recomputable, so losing one loses only time, and it is removed with the chunk by `forget` and `purge`.
//!
//! The level is a name, not an enum: the rules that derive it live in `sageant-trust` (which depends on the evidence
//! tool), and the core only stores what they say, refusing a name that is not one of [`TRUST_LEVELS`].

use crate::error::Error;
use crate::model::{ChunkId, Timestamp};

/// The model that derives the level, such as the proposal in `sageant-trust`. Part of the storage key.
pub const TRUST_MODEL: &str = "trust-v1";

/// The level names a snapshot may hold: `unrated` (outside the order), then low to high.
pub const TRUST_LEVELS: [&str; 6] = [
    "unrated",
    "low",
    "doubtful",
    "unproven",
    "corroborated",
    "well-corroborated",
];

/// The most reasons a snapshot holds.
pub const MAX_TRUST_REASONS: usize = 16;
/// The longest a reason may be, in bytes.
pub const MAX_TRUST_REASON_BYTES: usize = 200;

/// A level filed against one version of a chunk, with the counts and reasons behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustSnapshot {
    pub(crate) id: ChunkId,
    pub(crate) version: u32,
    pub(crate) model_id: String,
    pub(crate) computed_at: Timestamp,
    pub(crate) level: &'static str,
    pub(crate) supporters: u32,
    pub(crate) contradictors: u32,
    pub(crate) reasons: Vec<String>,
}

impl TrustSnapshot {
    /// A snapshot of `level` for version `version` of `id`, computed at `computed_at`, under [`TRUST_MODEL`]. Building
    /// one stores nothing; see [`TrustStore`].
    ///
    /// # Errors
    /// `Invalid("trust level")` for a name not in [`TRUST_LEVELS`]; `Invalid("trust version")` for version 0;
    /// `TooLarge` for more than [`MAX_TRUST_REASONS`] reasons or one over [`MAX_TRUST_REASON_BYTES`];
    /// `Invalid("trust reason")` for an empty reason or one with a control character.
    pub fn new(
        id: &ChunkId,
        version: u32,
        level: &str,
        supporters: u32,
        contradictors: u32,
        reasons: &[String],
        computed_at: Timestamp,
    ) -> Result<Self, Error> {
        let level = TRUST_LEVELS
            .iter()
            .find(|l| **l == level)
            .ok_or(Error::Invalid("trust level"))?;
        if version == 0 {
            return Err(Error::Invalid("trust version"));
        }
        if reasons.len() > MAX_TRUST_REASONS {
            return Err(Error::TooLarge {
                measured: reasons.len(),
                cap: MAX_TRUST_REASONS,
            });
        }
        for r in reasons {
            if r.len() > MAX_TRUST_REASON_BYTES {
                return Err(Error::TooLarge {
                    measured: r.len(),
                    cap: MAX_TRUST_REASON_BYTES,
                });
            }
            if r.is_empty() || r.chars().any(char::is_control) {
                return Err(Error::Invalid("trust reason"));
            }
        }
        Ok(Self {
            id: id.clone(),
            version,
            model_id: TRUST_MODEL.to_owned(),
            computed_at,
            level,
            supporters,
            contradictors,
            reasons: reasons.to_vec(),
        })
    }
    /// The chunk it is about.
    #[must_use]
    pub fn id(&self) -> &ChunkId {
        &self.id
    }
    /// The chunk version it was computed for.
    #[must_use]
    pub fn version(&self) -> u32 {
        self.version
    }
    /// The model that produced it.
    #[must_use]
    pub fn model_id(&self) -> &str {
        &self.model_id
    }
    /// When it was computed, in the caller's time.
    #[must_use]
    pub fn computed_at(&self) -> Timestamp {
        self.computed_at
    }
    /// The level's name, one of [`TRUST_LEVELS`].
    #[must_use]
    pub fn level(&self) -> &'static str {
        self.level
    }
    /// How many independent pieces of support counted.
    #[must_use]
    pub fn supporters(&self) -> u32 {
        self.supporters
    }
    /// How many independent contradictions counted.
    #[must_use]
    pub fn contradictors(&self) -> u32 {
        self.contradictors
    }
    /// The reasons, in words, never content.
    #[must_use]
    pub fn reasons(&self) -> &[String] {
        &self.reasons
    }
}

/// Reading and writing trust snapshots. A snapshot is derived data: recording one is not an audited write, changes no
/// chunk, and is removed with the chunk by `forget` and `purge`.
pub trait TrustStore {
    /// File `snapshot` for its chunk and version, replacing any in that slot.
    ///
    /// # Errors
    /// `NotFound` or `Forgotten`; `Invalid("trust version")` when the chunk has not reached that version; `Conflict`
    /// if the chunk changed while recording; `Backend` or `Corrupt`.
    fn record_trust(&mut self, snapshot: &TrustSnapshot) -> Result<(), Error>;
    /// Every snapshot of `id`, ordered by version then model id.
    ///
    /// # Errors
    /// `NotFound` or `Forgotten`; `Backend` or `Corrupt`.
    fn trust_snapshots(&self, id: &ChunkId) -> Result<Vec<TrustSnapshot>, Error>;
}
