// SPDX-License-Identifier: MIT OR Apache-2.0
//! A link from a chunk here to a chunk in another graph (ROADMAP X4; `docs/DESIGN-CROSS-GRAPH-LINKS.md` sections 2 and
//! 3), and the stub of the target's description it may carry.
//!
//! A stub is the linker's copy of what the other graph said about the target: it is the remote's claim, untrusted text,
//! labelled as such wherever it is shown, and never part of any chunk's content. This release stores it and nothing
//! more; checking a stub against fetched content comes later.

use crate::sha256::sha256_hex;
use crate::store::check_text;
use crate::{Address, ChunkId, Error, LinkKind, PinCheck, Timestamp};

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

/// Whether a remote link's stub was checked against content a host fetched from the other graph. It says the bytes
/// matched the pin, never that the graph is who its address claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Verified {
    /// Not checked (the default, and what an import starts at).
    No,
    /// The fetched content hashes to the pin and holds the stub's snippet: this text was in a chunk with that hash.
    Yes,
    /// A check was made and failed: the content does not hash to the pin, or the snippet is not in it. The stub is
    /// kept as it was and is stale.
    Failed,
}

impl Verified {
    /// The name stored and shown: `no`, `yes` or `failed`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Yes => "yes",
            Self::Failed => "failed",
        }
    }

    /// Read a name back.
    ///
    /// # Errors
    /// `Invalid("verified")` for anything but `no`, `yes` or `failed`.
    pub fn parse(text: &str) -> Result<Self, Error> {
        match text {
            "no" => Ok(Self::No),
            "yes" => Ok(Self::Yes),
            "failed" => Ok(Self::Failed),
            _ => Err(Error::Invalid("verified")),
        }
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
    pub(crate) verified: Verified,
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
            verified: Verified::No,
        }
    }

    /// This link with its verification state set, as a store does after a check.
    #[must_use]
    pub(crate) fn with_verified(mut self, verified: Verified) -> Self {
        self.verified = verified;
        self
    }

    /// Check content a host fetched for this link's target against the pin and the stub: the SHA-256 of `content`
    /// must equal the pin's hash, and the stub's snippet (when it has one) must be a substring of `content`. Pure:
    /// it changes nothing; a store records the answer.
    ///
    /// # Errors
    /// `Invalid("unpinned link")` when the target has no pin (a floating reference is never verified);
    /// `Invalid("hash algorithm")` when the pin uses an algorithm this build cannot check; `NotNormalised` unless
    /// `content` is known to be NFC.
    pub fn check_fetched(&self, content: &str) -> Result<Verified, Error> {
        let pin = self.target.pin().ok_or(Error::Invalid("unpinned link"))?;
        check_text(content)?;
        match pin.check(&sha256_hex(content.as_bytes())) {
            PinCheck::Unverifiable => Err(Error::Invalid("hash algorithm")),
            PinCheck::Mismatch => Ok(Verified::Failed),
            PinCheck::Match => {
                let snippet = self.stub.as_ref().map_or("", Stub::snippet);
                if snippet.is_empty() || content.contains(snippet) {
                    Ok(Verified::Yes)
                } else {
                    Ok(Verified::Failed)
                }
            }
        }
    }

    /// This link with the mark [`check_fetched`](Self::check_fetched) gives for `content`; the only way outside this
    /// crate to get a link marked checked, so a mark is never set without a check.
    ///
    /// # Errors
    /// As [`check_fetched`](Self::check_fetched).
    pub fn checked_against(&self, content: &str) -> Result<Self, Error> {
        let verified = self.check_fetched(content)?;
        Ok(self.clone().with_verified(verified))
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

    /// Whether the stub was checked against fetched content. [`Verified::No`] until a store records a check.
    #[must_use]
    pub fn verified(&self) -> Verified {
        self.verified
    }
}
