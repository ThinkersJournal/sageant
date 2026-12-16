// SPDX-License-Identifier: MIT OR Apache-2.0
//! A link from a chunk here to a chunk in another graph (ROADMAP X4; `docs/DESIGN-CROSS-GRAPH-LINKS.md` sections 2 and
//! 3), and the stub of the target's description it may carry.
//!
//! A stub is the linker's copy of what the other graph said about the target: it is the remote's claim, untrusted text,
//! labelled as such wherever it is shown, and never part of any chunk's content. This release stores it and nothing
//! more; checking a stub against fetched content comes later.

use crate::store::check_text;
use crate::{Address, ChunkId, Error, LinkKind, Timestamp};

/// The most remote links one chunk may hold.
pub const MAX_REMOTE_LINKS: usize = 64;
/// The longest stub label, in bytes.
const MAX_LABEL: usize = 120;
/// The longest stub snippet, in bytes.
const MAX_SNIPPET: usize = 400;

impl LinkKind {
    /// Whether a link of this kind may point into another graph. `part-of` and `derived-from` may not: their cycle
    /// check and the decay maintainer's dependency rule read only this graph.
    #[must_use]
    pub fn allows_remote(self) -> bool {
        matches!(
            self,
            Self::Cites | Self::Related | Self::CorroboratedBy | Self::ContradictedBy
        )
    }
}

/// The stored copy of a remote target's description: a label and a short snippet, both NFC text under their caps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stub {
    label: String,
    snippet: String,
}

impl Stub {
    /// A stub.
    ///
    /// # Errors
    /// `Invalid("stub label")` for an empty label; `TooLarge` over 120 bytes of label or 400 of snippet;
    /// `NotNormalised` unless both are known to be NFC.
    pub fn new(label: &str, snippet: &str) -> Result<Self, Error> {
        if label.is_empty() {
            return Err(Error::Invalid("stub label"));
        }
        for (text, cap) in [(label, MAX_LABEL), (snippet, MAX_SNIPPET)] {
            if text.len() > cap {
                return Err(Error::TooLarge {
                    measured: text.len(),
                    cap,
                });
            }
            if !text.is_empty() {
                check_text(text)?;
            }
        }
        Ok(Self {
            label: label.to_owned(),
            snippet: snippet.to_owned(),
        })
    }

    /// The label.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The snippet, possibly empty.
    #[must_use]
    pub fn snippet(&self) -> &str {
        &self.snippet
    }
}

/// A link from `from` (at the version current when it was made) to a chunk in another graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteLink {
    pub(crate) from: ChunkId,
    pub(crate) from_version: u32,
    pub(crate) kind: LinkKind,
    pub(crate) target: Address,
    pub(crate) stub: Option<Stub>,
    pub(crate) created_at: Timestamp,
}

impl RemoteLink {
    /// A remote link, as a store builds one after it has checked the rules.
    #[must_use]
    pub fn new(
        from: ChunkId,
        from_version: u32,
        kind: LinkKind,
        target: Address,
        stub: Option<Stub>,
        created_at: Timestamp,
    ) -> Self {
        Self {
            from,
            from_version,
            kind,
            target,
            stub,
            created_at,
        }
    }

    /// Whether a link of `kind` may be remote.
    ///
    /// # Errors
    /// `Invalid("remote link kind")` for `part-of` and `derived-from`.
    pub fn check_kind(kind: LinkKind) -> Result<(), Error> {
        if kind.allows_remote() {
            Ok(())
        } else {
            Err(Error::Invalid("remote link kind"))
        }
    }

    /// The source chunk.
    #[must_use]
    pub fn from(&self) -> &ChunkId {
        &self.from
    }

    /// The source version the link was attached to.
    #[must_use]
    pub fn from_version(&self) -> u32 {
        self.from_version
    }

    /// The link's kind.
    #[must_use]
    pub fn kind(&self) -> LinkKind {
        self.kind
    }

    /// The target in the other graph.
    #[must_use]
    pub fn target(&self) -> &Address {
        &self.target
    }

    /// The remote's claim about the target, if one was kept. Untrusted text.
    #[must_use]
    pub fn stub(&self) -> Option<&Stub> {
        self.stub.as_ref()
    }

    /// When the link was made.
    #[must_use]
    pub fn created_at(&self) -> Timestamp {
        self.created_at
    }
}
