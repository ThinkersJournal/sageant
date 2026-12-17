// SPDX-License-Identifier: MIT OR Apache-2.0
//! Stored records (CONTRACT D17): a canonical, versioned byte format for chunks and links.
//!
//! A record is the header line, then each field as `name byte_len\n` followed by exactly that many bytes and a
//! newline. Fields come in one fixed order, so `decode` then `encode` is the identity and a decoder can reject
//! anything non-canonical by comparing. Decoding verifies what it can: the content hash, that the text is one the
//! store would accept, and the id of a first version. A corrupt or forged record is `Error::Corrupt`, never trusted.

use crate::Error;
use crate::lifecycle::{Action, AuditEvent, Tombstone};
use crate::model::{Chunk, ChunkId, Confidence, Link, LinkKind, Origin, Status, Timestamp};
use crate::sha256::sha256_hex;
use crate::share::Share;
use crate::store::check_text;
use crate::trust::TrustSnapshot;
use crate::worth::{COMPONENT_NAMES, Component, Worth, WorthSnapshot};
use crate::{Address, RemoteLink, Stub, Verified};

const CHUNK_HEADER: &str = "sageant-chunk/1\n";
const LINK_HEADER: &str = "sageant-link/1\n";
const AUDIT_HEADER: &str = "sageant-audit/1\n";
const TOMBSTONE_HEADER: &str = "sageant-tombstone/1\n";
const REMOTE_LINK_HEADER: &str = "sageant-remote-link/1\n";
/// A remote link whose stub was checked (or failed a check) carries one more field, and this header. A link never
/// checked keeps the first header, so a store that never verifies anything stays readable by a build that predates it.
const REMOTE_LINK_HEADER_V2: &str = "sageant-remote-link/2\n";

fn put_field(out: &mut Vec<u8>, name: &str, value: &[u8]) {
    out.extend_from_slice(name.as_bytes());
    out.push(b' ');
    out.extend_from_slice(value.len().to_string().as_bytes());
    out.push(b'\n');
    out.extend_from_slice(value);
    out.push(b'\n');
}

fn origin_name(o: Origin) -> &'static str {
    match o {
        Origin::User => "User",
        Origin::Tool => "Tool",
        Origin::Web => "Web",
        Origin::Agent => "Agent",
        Origin::Model => "Model",
    }
}

fn status_name(s: Status) -> &'static str {
    match s {
        Status::Active => "Active",
        Status::Archived => "Archived",
    }
}

struct Cursor<'a> {
    rest: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn header(&mut self, header: &str) -> Result<(), Error> {
        self.rest = self
            .rest
            .strip_prefix(header.as_bytes())
            .ok_or(Error::Corrupt("header"))?;
        Ok(())
    }

    /// The next field, which must be called `name`.
    fn field(&mut self, name: &str) -> Result<&'a str, Error> {
        let end = self
            .rest
            .iter()
            .position(|&b| b == b'\n')
            .ok_or(Error::Corrupt("truncated"))?;
        let line = std::str::from_utf8(&self.rest[..end]).map_err(|_| Error::Corrupt("text"))?;
        let len: usize = line
            .strip_prefix(name)
            .and_then(|r| r.strip_prefix(' '))
            .and_then(|n| n.parse().ok())
            .ok_or(Error::Corrupt("field"))?;
        let body = &self.rest[end + 1..];
        let value = body.get(..len).ok_or(Error::Corrupt("truncated"))?;
        if body.get(len) != Some(&b'\n') {
            return Err(Error::Corrupt("truncated"));
        }
        self.rest = &body[len + 1..];
        std::str::from_utf8(value).map_err(|_| Error::Corrupt("text"))
    }

    fn finish(&self) -> Result<(), Error> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(Error::Corrupt("trailing bytes"))
        }
    }
}

fn number<T: core::str::FromStr>(text: &str) -> Result<T, Error> {
    text.parse().map_err(|_| Error::Corrupt("number"))
}

fn id(text: &str) -> Result<ChunkId, Error> {
    ChunkId::parse(text).map_err(|_| Error::Corrupt("id"))
}

impl Chunk {
    /// The canonical stored form of this version.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = CHUNK_HEADER.as_bytes().to_vec();
        put_field(&mut out, "id", self.id.as_str().as_bytes());
        put_field(&mut out, "version", self.version.to_string().as_bytes());
        put_field(&mut out, "collection", self.collection.as_bytes());
        put_field(&mut out, "kind", self.kind.as_bytes());
        put_field(&mut out, "content", self.content.as_bytes());
        put_field(&mut out, "content_hash", self.content_hash.as_bytes());
        put_field(&mut out, "origin", origin_name(self.origin).as_bytes());
        put_field(&mut out, "source", self.source.as_bytes());
        put_field(&mut out, "status", status_name(self.status).as_bytes());
        put_field(
            &mut out,
            "created_at",
            self.created_at.0.to_string().as_bytes(),
        );
        out
    }

    /// Read a stored version back, verifying it.
    ///
    /// # Errors
    /// `Corrupt` for anything that is not exactly what `encode` writes, or whose content hash, text or (for a first
    /// version) id does not check out.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut cur = Cursor { rest: bytes };
        cur.header(CHUNK_HEADER)?;
        let chunk_id = id(cur.field("id")?)?;
        let version: u32 = number(cur.field("version")?)?;
        let collection = cur.field("collection")?.to_owned();
        let kind = cur.field("kind")?.to_owned();
        let content = cur.field("content")?.to_owned();
        let content_hash = cur.field("content_hash")?.to_owned();
        let origin = match cur.field("origin")? {
            "User" => Origin::User,
            "Tool" => Origin::Tool,
            "Web" => Origin::Web,
            "Agent" => Origin::Agent,
            "Model" => Origin::Model,
            _ => return Err(Error::Corrupt("origin")),
        };
        let source = cur.field("source")?.to_owned();
        let status = match cur.field("status")? {
            "Active" => Status::Active,
            "Archived" => Status::Archived,
            _ => return Err(Error::Corrupt("status")),
        };
        let created_at = Timestamp(number(cur.field("created_at")?)?);
        cur.finish()?;
        if version == 0 || collection.is_empty() || kind.is_empty() {
            return Err(Error::Corrupt("fields"));
        }
        if check_text(&content).is_err() {
            return Err(Error::Corrupt("content"));
        }
        if sha256_hex(content.as_bytes()) != content_hash {
            return Err(Error::Corrupt("content hash"));
        }
        if version == 1 && ChunkId::derive(&collection, &content_hash) != chunk_id {
            return Err(Error::Corrupt("id"));
        }
        let chunk = Self {
            id: chunk_id,
            version,
            collection,
            kind,
            content,
            content_hash,
            origin,
            source,
            confidence: Confidence::Unconfirmed,
            status,
            created_at,
        };
        if chunk.encode() != bytes {
            return Err(Error::Corrupt("not canonical"));
        }
        Ok(chunk)
    }
}

impl RemoteLink {
    /// The canonical stored form of this remote link. An absent stub is an empty label.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let header = if self.verified == Verified::No {
            REMOTE_LINK_HEADER
        } else {
            REMOTE_LINK_HEADER_V2
        };
        let mut out = header.as_bytes().to_vec();
        put_field(&mut out, "from", self.from.as_str().as_bytes());
        put_field(
            &mut out,
            "from_version",
            self.from_version.to_string().as_bytes(),
        );
        put_field(&mut out, "kind", self.kind.name().as_bytes());
        put_field(&mut out, "target", self.target.to_string().as_bytes());
        put_field(
            &mut out,
            "label",
            self.stub.as_ref().map_or("", Stub::label).as_bytes(),
        );
        put_field(
            &mut out,
            "snippet",
            self.stub.as_ref().map_or("", Stub::snippet).as_bytes(),
        );
        put_field(
            &mut out,
            "created_at",
            self.created_at.0.to_string().as_bytes(),
        );
        if self.verified != Verified::No {
            put_field(&mut out, "verified", self.verified.name().as_bytes());
        }
        out
    }

    /// Read a stored remote link back, verifying it.
    ///
    /// # Errors
    /// `Corrupt` for anything that is not exactly what `encode` writes, or whose kind may not be remote.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut cur = Cursor { rest: bytes };
        let checked = bytes.starts_with(REMOTE_LINK_HEADER_V2.as_bytes());
        cur.header(if checked {
            REMOTE_LINK_HEADER_V2
        } else {
            REMOTE_LINK_HEADER
        })?;
        let from = id(cur.field("from")?)?;
        let from_version: u32 = number(cur.field("from_version")?)?;
        let kind = LinkKind::parse(cur.field("kind")?).map_err(|_| Error::Corrupt("kind"))?;
        if !kind.allows_remote() {
            return Err(Error::Corrupt("kind"));
        }
        let target = Address::parse(cur.field("target")?).map_err(|_| Error::Corrupt("target"))?;
        let label = cur.field("label")?;
        let snippet = cur.field("snippet")?;
        let stub = if label.is_empty() && snippet.is_empty() {
            None
        } else {
            Some(Stub::new(label, snippet).map_err(|_| Error::Corrupt("stub"))?)
        };
        let created_at = Timestamp(number(cur.field("created_at")?)?);
        // The second header always carries a mark, and never `no` (an unmarked link is written under the first).
        let verified = if checked {
            match Verified::parse(cur.field("verified")?) {
                Ok(v) if v != Verified::No => v,
                _ => return Err(Error::Corrupt("verified")),
            }
        } else {
            Verified::No
        };
        cur.finish()?;
        Ok(Self {
            from,
            from_version,
            kind,
            target,
            stub,
            created_at,
            verified,
        })
    }
}

impl Link {
    /// The canonical stored form of this link.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = LINK_HEADER.as_bytes().to_vec();
        put_field(&mut out, "from", self.from.as_str().as_bytes());
        put_field(
            &mut out,
            "from_version",
            self.from_version.to_string().as_bytes(),
        );
        put_field(&mut out, "kind", self.kind.name().as_bytes());
        put_field(&mut out, "to", self.to.as_str().as_bytes());
        put_field(
            &mut out,
            "created_at",
            self.created_at.0.to_string().as_bytes(),
        );
        out
    }

    /// Read a stored link back, verifying it.
    ///
    /// # Errors
    /// `Corrupt` for anything that is not exactly what `encode` writes.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut cur = Cursor { rest: bytes };
        cur.header(LINK_HEADER)?;
        let from = id(cur.field("from")?)?;
        let from_version: u32 = number(cur.field("from_version")?)?;
        let kind = LinkKind::parse(cur.field("kind")?).map_err(|_| Error::Corrupt("kind"))?;
        let to = id(cur.field("to")?)?;
        let created_at = Timestamp(number(cur.field("created_at")?)?);
        cur.finish()?;
        if from_version == 0 {
            return Err(Error::Corrupt("fields"));
        }
        let link = Self {
            from,
            from_version,
            kind,
            to,
            created_at,
        };
        if link.encode() != bytes {
            return Err(Error::Corrupt("not canonical"));
        }
        Ok(link)
    }
}

impl AuditEvent {
    /// The canonical stored form of this entry. An entry about no chunk has an empty `id` field.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = AUDIT_HEADER.as_bytes().to_vec();
        put_field(&mut out, "at", self.at.0.to_string().as_bytes());
        put_field(&mut out, "action", self.action.name().as_bytes());
        put_field(
            &mut out,
            "id",
            self.id.as_ref().map_or("", ChunkId::as_str).as_bytes(),
        );
        put_field(&mut out, "actor", self.actor.as_bytes());
        put_field(&mut out, "reason", self.reason.as_bytes());
        out
    }

    /// Read a stored entry back, verifying it.
    ///
    /// # Errors
    /// `Corrupt` for anything that is not exactly what `encode` writes.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut cur = Cursor { rest: bytes };
        cur.header(AUDIT_HEADER)?;
        let at = Timestamp(number(cur.field("at")?)?);
        let action = Action::parse(cur.field("action")?).map_err(|_| Error::Corrupt("action"))?;
        let id_text = cur.field("id")?;
        let id = if id_text.is_empty() {
            None
        } else {
            Some(id(id_text)?)
        };
        let actor = cur.field("actor")?.to_owned();
        let reason = cur.field("reason")?.to_owned();
        cur.finish()?;
        let event = Self::new(at, action, id, &actor, &reason);
        if event.encode() != bytes {
            return Err(Error::Corrupt("not canonical"));
        }
        Ok(event)
    }
}

impl Tombstone {
    /// The canonical stored form of this tombstone. An absent keyed hash is an empty field.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = TOMBSTONE_HEADER.as_bytes().to_vec();
        put_field(&mut out, "id", self.id.as_str().as_bytes());
        put_field(&mut out, "collection", self.collection.as_bytes());
        put_field(
            &mut out,
            "versions_removed",
            self.versions_removed.to_string().as_bytes(),
        );
        put_field(&mut out, "at", self.at.0.to_string().as_bytes());
        put_field(&mut out, "actor", self.actor.as_bytes());
        put_field(&mut out, "reason", self.reason.as_bytes());
        put_field(
            &mut out,
            "keyed_hash",
            self.keyed_hash.as_deref().unwrap_or("").as_bytes(),
        );
        out
    }

    /// Read a stored tombstone back, verifying it.
    ///
    /// # Errors
    /// `Corrupt` for anything that is not exactly what `encode` writes.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut cur = Cursor { rest: bytes };
        cur.header(TOMBSTONE_HEADER)?;
        let tomb_id = id(cur.field("id")?)?;
        let collection = cur.field("collection")?.to_owned();
        let versions_removed: u32 = number(cur.field("versions_removed")?)?;
        let at = Timestamp(number(cur.field("at")?)?);
        let actor = cur.field("actor")?.to_owned();
        let reason = cur.field("reason")?.to_owned();
        let hash = cur.field("keyed_hash")?;
        cur.finish()?;
        let tombstone = Self::new(
            tomb_id,
            &collection,
            versions_removed,
            at,
            &actor,
            &reason,
            (!hash.is_empty()).then_some(hash),
        );
        if tombstone.encode() != bytes {
            return Err(Error::Corrupt("not canonical"));
        }
        Ok(tombstone)
    }
}

const WORTH_HEADER: &str = "sageant-worth/1\n";

/// A model id is part of a storage key, so it may not hold a `/` or anything that could confuse a prefix scan.
fn model_id_ok(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

impl WorthSnapshot {
    /// The canonical stored form of this snapshot: numbers only, never content.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = WORTH_HEADER.as_bytes().to_vec();
        put_field(&mut out, "id", self.id.as_str().as_bytes());
        put_field(
            &mut out,
            "version",
            self.worth.version().to_string().as_bytes(),
        );
        put_field(&mut out, "model", self.model_id.as_bytes());
        put_field(
            &mut out,
            "half_life",
            self.worth.half_life().to_string().as_bytes(),
        );
        put_field(
            &mut out,
            "computed_at",
            self.computed_at.0.to_string().as_bytes(),
        );
        put_field(
            &mut out,
            "score_bp",
            self.worth.score_bp().to_string().as_bytes(),
        );
        for c in self.worth.components() {
            put_field(
                &mut out,
                c.name(),
                format!("{} {}", c.raw(), c.bp()).as_bytes(),
            );
        }
        out
    }

    /// Read a stored snapshot back, verifying it.
    ///
    /// # Errors
    /// `Corrupt` for anything that is not exactly what `encode` writes, a score that is not the sum of its
    /// components, a zero version or half-life, or a model id that is not safe in a key.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut cur = Cursor { rest: bytes };
        cur.header(WORTH_HEADER)?;
        let chunk_id = id(cur.field("id")?)?;
        let version: u32 = number(cur.field("version")?)?;
        let model_id = cur.field("model")?.to_owned();
        let half_life: u64 = number(cur.field("half_life")?)?;
        let computed_at = Timestamp(number(cur.field("computed_at")?)?);
        let score_bp: u32 = number(cur.field("score_bp")?)?;
        let mut parts = Vec::with_capacity(4);
        for name in COMPONENT_NAMES {
            let value = cur.field(name)?;
            let (raw, bp) = value.split_once(' ').ok_or(Error::Corrupt("component"))?;
            parts.push(Component {
                name,
                raw: number(raw)?,
                bp: number(bp)?,
            });
        }
        cur.finish()?;
        if version == 0 || half_life == 0 || !model_id_ok(&model_id) {
            return Err(Error::Corrupt("fields"));
        }
        let components: [Component; 4] =
            parts.try_into().map_err(|_| Error::Corrupt("component"))?;
        let sum: u64 = components.iter().map(|c| u64::from(c.bp)).sum();
        if sum != u64::from(score_bp) {
            return Err(Error::Corrupt("score"));
        }
        let snapshot = Self {
            id: chunk_id,
            model_id,
            computed_at,
            worth: Worth::from_parts(score_bp, components, version, half_life),
        };
        if snapshot.encode() != bytes {
            return Err(Error::Corrupt("not canonical"));
        }
        Ok(snapshot)
    }
}

const TRUST_HEADER: &str = "sageant-trust/1\n";

impl TrustSnapshot {
    /// The canonical stored form of this snapshot: a level, counts and reasons in our own words, never content.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = TRUST_HEADER.as_bytes().to_vec();
        put_field(&mut out, "id", self.id.as_str().as_bytes());
        put_field(&mut out, "version", self.version.to_string().as_bytes());
        put_field(&mut out, "model", self.model_id.as_bytes());
        put_field(
            &mut out,
            "computed_at",
            self.computed_at.0.to_string().as_bytes(),
        );
        put_field(&mut out, "level", self.level.as_bytes());
        put_field(
            &mut out,
            "supporters",
            self.supporters.to_string().as_bytes(),
        );
        put_field(
            &mut out,
            "contradictors",
            self.contradictors.to_string().as_bytes(),
        );
        put_field(
            &mut out,
            "reasons",
            self.reasons.len().to_string().as_bytes(),
        );
        for r in &self.reasons {
            put_field(&mut out, "reason", r.as_bytes());
        }
        out
    }

    /// Read a stored snapshot back, verifying it.
    ///
    /// # Errors
    /// `Corrupt` for anything that is not exactly what `encode` writes, a level that is not one of the known names, a
    /// zero version, reasons the constructor would refuse, or a model id that is not safe in a key.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut cur = Cursor { rest: bytes };
        cur.header(TRUST_HEADER)?;
        let chunk_id = id(cur.field("id")?)?;
        let version: u32 = number(cur.field("version")?)?;
        let model_id = cur.field("model")?.to_owned();
        let computed_at = Timestamp(number(cur.field("computed_at")?)?);
        let level = cur.field("level")?.to_owned();
        let supporters: u32 = number(cur.field("supporters")?)?;
        let contradictors: u32 = number(cur.field("contradictors")?)?;
        let count: usize = number(cur.field("reasons")?)?;
        if count > crate::trust::MAX_TRUST_REASONS {
            return Err(Error::Corrupt("reasons"));
        }
        let mut reasons = Vec::with_capacity(count);
        for _ in 0..count {
            reasons.push(cur.field("reason")?.to_owned());
        }
        cur.finish()?;
        if !model_id_ok(&model_id) {
            return Err(Error::Corrupt("fields"));
        }
        let mut snapshot = Self::new(
            &chunk_id,
            version,
            &level,
            supporters,
            contradictors,
            &reasons,
            computed_at,
        )
        .map_err(|_| Error::Corrupt("fields"))?;
        snapshot.model_id = model_id;
        if snapshot.encode() != bytes {
            return Err(Error::Corrupt("not canonical"));
        }
        Ok(snapshot)
    }
}

const SHARE_HEADER: &str = "sageant-share/1\n";

impl Share {
    /// The canonical stored form of this share: a collection name, a chunk id, an optional pin and a time; never content.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = SHARE_HEADER.as_bytes().to_vec();
        put_field(&mut out, "collection", self.collection.as_bytes());
        put_field(&mut out, "chunk", self.chunk.as_str().as_bytes());
        let pin = self.pin.map(|v| v.to_string()).unwrap_or_default();
        put_field(&mut out, "pin", pin.as_bytes());
        put_field(&mut out, "at", self.at.0.to_string().as_bytes());
        out
    }

    /// Read a stored share back, verifying it.
    ///
    /// # Errors
    /// `Corrupt` for anything that is not exactly what `encode` writes, an empty collection or a pin of 0.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        let mut cur = Cursor { rest: bytes };
        cur.header(SHARE_HEADER)?;
        let collection = cur.field("collection")?.to_owned();
        let chunk = id(cur.field("chunk")?)?;
        let pin_text = cur.field("pin")?;
        let pin = if pin_text.is_empty() {
            None
        } else {
            Some(number::<u32>(pin_text)?)
        };
        let at = Timestamp(number(cur.field("at")?)?);
        cur.finish()?;
        if collection.is_empty() || pin == Some(0) {
            return Err(Error::Corrupt("fields"));
        }
        let share = Self {
            collection,
            chunk,
            pin,
            at,
        };
        if share.encode() != bytes {
            return Err(Error::Corrupt("not canonical"));
        }
        Ok(share)
    }
}
