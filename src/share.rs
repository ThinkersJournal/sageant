// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sharing by reference (ROADMAP X5, `docs/DESIGN-SHARING.md`): a share puts a chunk lineage into another collection's
//! membership without copying it. The chunk stays one object in its home collection with its own id and hash.
//!
//! **Sharing is membership, not visibility.** Reads are open to every client today (the grants cover writes only), so a
//! share reveals nothing new; it says where a chunk is listed and what a listing there shows.

use crate::model::{ChunkId, Timestamp};

/// A chunk lineage listed in a collection other than its home, optionally pinned to one version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Share {
    pub(crate) collection: String,
    pub(crate) chunk: ChunkId,
    pub(crate) pin: Option<u32>,
    pub(crate) at: Timestamp,
}

impl Share {
    /// A share of `chunk` into `collection`, optionally pinned to one version, made at `at`. Building one stores
    /// nothing; a store checks and files it.
    #[must_use]
    pub fn new(collection: &str, chunk: &ChunkId, pin: Option<u32>, at: Timestamp) -> Self {
        Self {
            collection: collection.to_owned(),
            chunk: chunk.clone(),
            pin,
            at,
        }
    }
    /// The collection it is listed in.
    #[must_use]
    pub fn collection(&self) -> &str {
        &self.collection
    }
    /// The chunk shared.
    #[must_use]
    pub fn chunk(&self) -> &ChunkId {
        &self.chunk
    }
    /// The version it is pinned to, or `None` for the head (it floats).
    #[must_use]
    pub fn pin(&self) -> Option<u32> {
        self.pin
    }
    /// When it was shared.
    #[must_use]
    pub fn at(&self) -> Timestamp {
        self.at
    }
    /// The version a listing shows when the chunk's head is `head`: the pin if there is one, else the head.
    #[must_use]
    pub fn shown_version(&self, head: u32) -> u32 {
        self.pin.unwrap_or(head)
    }
}
