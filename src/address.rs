// SPDX-License-Identifier: MIT OR Apache-2.0
//! The address of one thing in one graph (ROADMAP X4; `docs/DESIGN-CROSS-GRAPH-LINKS.md` section 1).
//!
//! A [`ChunkId`] is derived from a collection name and the first version's content hash, so two graphs holding the same
//! text under the same collection name derive the same id. An [`Address`] adds the graph, and optionally a [`Pin`]: one
//! version of the chunk and the hash of its content. An address without a pin floats to the lineage; one with a pin
//! names a fixed version that can be checked against what was fetched. The hash algorithm is always part of the pin,
//! so a later change of hash needs no change of format.
//!
//! Nothing here fetches anything or knows where a graph is: a graph id is an identity, never a location.

use core::fmt;

use crate::{ChunkId, Error, sha256_hex};

/// The scheme prefix, with its format version. Anything else is refused, so a later format cannot be misread.
const SCHEME: &str = "sageant:1:";
/// The one algorithm this build can check.
const SHA_256: &str = "sha-256";
/// The longest algorithm name read.
const MAX_ALG: usize = 32;
/// The longest hash read for an algorithm this build cannot check, in hex characters.
const MAX_HASH: usize = 128;

fn is_lower_hex(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The identity of a graph: 64 lowercase hex characters. It names a graph, not a place; it is never derived from a
/// location, and a copy of a store keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GraphId(String);

impl GraphId {
    /// Read an id from its hex text.
    ///
    /// # Errors
    /// `Invalid("graph id")` unless it is exactly 64 lowercase hex characters.
    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.len() == 64 && is_lower_hex(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(Error::Invalid("graph id"))
        }
    }

    /// The id that is the SHA-256 of `seed`. The caller supplies random bytes to mint a new graph's id; nothing here
    /// draws randomness.
    #[must_use]
    pub fn from_seed(seed: &[u8]) -> Self {
        Self(sha256_hex(seed))
    }

    /// The id as hex text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GraphId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a pin says about a content hash it is checked against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinCheck {
    /// The hash is the pinned one.
    Match,
    /// The hash differs from the pinned one.
    Mismatch,
    /// The pin uses an algorithm this build cannot check; it is never taken as a match.
    Unverifiable,
}

/// One version of a chunk and the hash of its content, with the algorithm that made the hash.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pin {
    version: u32,
    algorithm: String,
    content_hash: String,
}

impl Pin {
    /// A pin by SHA-256, the algorithm sageant stores.
    ///
    /// # Errors
    /// `Invalid("pin version")` for version 0; `Invalid("hash")` unless `content_hash` is 64 lowercase hex characters
    /// (a truncated hash is a different name and is refused).
    pub fn sha256(version: u32, content_hash: &str) -> Result<Self, Error> {
        Self::new(version, SHA_256, content_hash)
    }

    /// A pin by any named algorithm. Only `sha-256` can be checked; another name is kept as written and reads as
    /// [`PinCheck::Unverifiable`].
    ///
    /// # Errors
    /// `Invalid("pin version")` for version 0; `Invalid("hash algorithm")` unless the name is 1 to 32 characters of
    /// lowercase letters, digits and `-`; `Invalid("hash")` for a `sha-256` hash that is not 64 lowercase hex
    /// characters, for any `sha-256-<bits>` truncation, or for another hash that is not 1 to 128 lowercase hex characters.
    pub fn new(version: u32, algorithm: &str, content_hash: &str) -> Result<Self, Error> {
        if version == 0 {
            return Err(Error::Invalid("pin version"));
        }
        let name_ok = !algorithm.is_empty()
            && algorithm.len() <= MAX_ALG
            && algorithm
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !name_ok {
            return Err(Error::Invalid("hash algorithm"));
        }
        let hash_ok = if algorithm == SHA_256 {
            content_hash.len() == 64 && is_lower_hex(content_hash)
        } else {
            !algorithm.starts_with("sha-256-")
                && !content_hash.is_empty()
                && content_hash.len() <= MAX_HASH
                && is_lower_hex(content_hash)
        };
        if !hash_ok {
            return Err(Error::Invalid("hash"));
        }
        Ok(Self {
            version,
            algorithm: algorithm.to_owned(),
            content_hash: content_hash.to_owned(),
        })
    }

    /// The pinned version, from 1.
    #[must_use]
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The hash algorithm's name.
    #[must_use]
    pub fn algorithm(&self) -> &str {
        &self.algorithm
    }

    /// The pinned content hash, lowercase hex.
    #[must_use]
    pub fn content_hash(&self) -> &str {
        &self.content_hash
    }

    /// Compare a SHA-256 content hash (as sageant stores it) with this pin. Another algorithm is never a match.
    #[must_use]
    pub fn check(&self, sha256_content_hash: &str) -> PinCheck {
        if self.algorithm != SHA_256 {
            PinCheck::Unverifiable
        } else if self.content_hash == sha256_content_hash {
            PinCheck::Match
        } else {
            PinCheck::Mismatch
        }
    }
}

/// A chunk in a graph, floating or pinned. Its text form is `sageant:1:<graph>/<chunk>` with an optional
/// `@<version>:<algorithm>:<hash>`: lowercase ASCII, safe in a URL, and to be treated as opaque by clients.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Address {
    graph: GraphId,
    chunk: ChunkId,
    pin: Option<Pin>,
}

impl Address {
    /// An address from its parts.
    #[must_use]
    pub fn new(graph: GraphId, chunk: ChunkId, pin: Option<Pin>) -> Self {
        Self { graph, chunk, pin }
    }

    /// Read an address from its text form.
    ///
    /// # Errors
    /// `Invalid("address scheme")` unless it starts with `sageant:1:`; `Invalid("address")` for a body that is not
    /// `<graph>/<chunk>` with an optional pin; `Invalid("graph id")`, `Invalid("id")`, `Invalid("pin")`,
    /// `Invalid("pin version")` (not a plain decimal from 1 to 4294967295), `Invalid("hash algorithm")` or
    /// `Invalid("hash")` for the part named.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let body = text
            .strip_prefix(SCHEME)
            .ok_or(Error::Invalid("address scheme"))?;
        let (target, pin) = match body.split_once('@') {
            Some((target, pin)) => (target, Some(pin)),
            None => (body, None),
        };
        let mut parts = target.split('/');
        let (Some(graph), Some(chunk), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(Error::Invalid("address"));
        };
        let graph = GraphId::parse(graph)?;
        let chunk = ChunkId::parse(chunk)?;
        let pin = pin.map(parse_pin).transpose()?;
        Ok(Self { graph, chunk, pin })
    }

    /// The graph.
    #[must_use]
    pub fn graph(&self) -> &GraphId {
        &self.graph
    }

    /// The chunk's lineage id.
    #[must_use]
    pub fn chunk(&self) -> &ChunkId {
        &self.chunk
    }

    /// The pin, if the address names one version.
    #[must_use]
    pub fn pin(&self) -> Option<&Pin> {
        self.pin.as_ref()
    }

    /// Whether the address names one version rather than the lineage.
    #[must_use]
    pub fn is_pinned(&self) -> bool {
        self.pin.is_some()
    }

    /// Whether the address is in `own`, the graph of the store asking. A link to a local chunk is stored as an
    /// ordinary local link, so a target has one spelling.
    #[must_use]
    pub fn is_local(&self, own: &GraphId) -> bool {
        &self.graph == own
    }
}

fn parse_pin(text: &str) -> Result<Pin, Error> {
    let mut parts = text.splitn(3, ':');
    let (Some(version), Some(algorithm), Some(hash)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(Error::Invalid("pin"));
    };
    let plain = !version.is_empty()
        && !version.starts_with('0')
        && version.bytes().all(|b| b.is_ascii_digit());
    let version = plain
        .then(|| version.parse::<u32>().ok())
        .flatten()
        .ok_or(Error::Invalid("pin version"))?;
    Pin::new(version, algorithm, hash)
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{SCHEME}{}/{}", self.graph, self.chunk.as_str())?;
        if let Some(pin) = &self.pin {
            write!(f, "@{}:{}:{}", pin.version, pin.algorithm, pin.content_hash)?;
        }
        Ok(())
    }
}
