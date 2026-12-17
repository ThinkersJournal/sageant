// SPDX-License-Identifier: MIT OR Apache-2.0

//! sageant: the Knowledge Store. Pre-release; see `docs/CONTRACT.md` for the decided design.
//!
//! The core does no I/O, reads no clock and draws no randomness: time comes from the caller and ids
//! are derived from content (CONTRACT D1).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod address;
mod decay;
mod error;
mod graph;
mod lifecycle;
mod maintain;
mod model;
#[cfg(feature = "nfc")]
mod nfc;
mod reader;
mod record;
mod remote;
mod retrieve;
mod screen;
mod sha256;
mod share;
mod store;
mod trust;
mod worth;
mod writer;

pub use address::{Address, GraphId, Pin, PinCheck};
pub use decay::{
    DecayMaintainer, DecayParams, DecayReport, DecayStore, Regime, check_pin_cap, pinned_bytes,
};
pub use error::Error;
pub use graph::{closes_cycle, derive_confidence};
pub use lifecycle::{
    Action, Actor, AuditEvent, LinkTarget, PersonAuthority, Removed, SecretOverride, Tombstone,
};
pub use maintain::{
    Applied, Change, Demoter, ExpireMaintainer, Maintainer, Plan, Promoter, Step, Why,
};
pub use model::{
    Chunk, ChunkId, ChunkRef, Confidence, Link, LinkKind, NewChunk, Origin, Status, Timestamp,
};
#[cfg(feature = "nfc")]
pub use nfc::{is_nfc, normalise_nfc};
pub use reader::{Filter, Reader};
pub use remote::{MAX_REMOTE_LINKS, RemoteLink, Stub, Verified};
pub use retrieve::{DefaultFuser, Fuser, Hit, Query, Reason, Retriever, order_hits};
#[cfg(feature = "redactant")]
pub use screen::RegisteredSecrets;
pub use screen::SecretScreen;
pub use sha256::sha256_hex;
pub use share::Share;
pub use store::MemoryStore;
pub use trust::{
    MAX_TRUST_REASON_BYTES, MAX_TRUST_REASONS, TRUST_LEVELS, TRUST_MODEL, TrustSnapshot, TrustStore,
};
pub use worth::{Component, WORTH_MODEL, Worth, WorthParams, WorthSnapshot, WorthStore, worth_of};
pub use writer::Writer;
