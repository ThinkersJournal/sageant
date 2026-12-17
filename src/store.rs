// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::{BTreeMap, BTreeSet};

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::Error;
use crate::address::{Address, GraphId};
use crate::decay::{DecayStore, check_pin_cap, pinned_bytes};
use crate::graph::{closes_cycle, derive_confidence};
use crate::lifecycle::{
    Action, Actor, AuditEvent, LinkTarget, PersonAuthority, Removed, SecretOverride, Tombstone,
};
use crate::model::{
    Chunk, ChunkId, ChunkRef, Confidence, Link, LinkKind, NewChunk, Origin, Status, Timestamp,
};
use crate::reader::{Filter, Reader};
use crate::remote::{MAX_REMOTE_LINKS, RemoteLink, Stub, Verified};
use crate::screen::SecretScreen;
use crate::share::Share;
use crate::trust::{TrustSnapshot, TrustStore};
use crate::worth::{WORTH_MODEL, Worth, WorthSnapshot, WorthStore};
use crate::writer::Writer;

/// The in-memory reference store. Ordered maps only, so no hash order can reach any output (CONTRACT D16).
#[derive(Default)]
pub struct MemoryStore {
    screen: Option<Box<dyn SecretScreen>>,
    lineages: BTreeMap<ChunkId, Vec<Chunk>>,
    links: BTreeMap<ChunkId, Vec<Link>>,
    caps: BTreeMap<String, usize>,
    budgets: BTreeMap<String, u64>,
    pins: BTreeSet<ChunkId>,
    tombstones: BTreeMap<ChunkId, Tombstone>,
    review: BTreeSet<ChunkId>,
    /// Derived worth snapshots by (chunk, version, model); removed with the chunk.
    worth: BTreeMap<(ChunkId, u32, String), WorthSnapshot>,
    /// Derived trust snapshots by (chunk, version, model); removed with the chunk.
    trust: BTreeMap<(ChunkId, u32, String), TrustSnapshot>,
    /// Shares by (collection, chunk): a lineage listed in a collection other than its home.
    shares: BTreeMap<(String, ChunkId), Share>,
    /// Remote links by source chunk, each list ordered by (kind, target); removed with the chunk.
    remote_links: BTreeMap<ChunkId, Vec<RemoteLink>>,
    /// This store's graph id, minted on first use and never changed.
    graph: OnceLock<GraphId>,
    audit: Vec<AuditEvent>,
    /// Set while a `Writer` call runs: names the actor on every entry that call appends.
    acting: Option<String>,
}

/// ASCII is NFC. Anything else is refused unless the `nfc` feature can verify it (CONTRACT D4).
pub(crate) fn check_text(content: &str) -> Result<(), Error> {
    if content.is_empty() {
        return Err(Error::Invalid("content"));
    }
    let Some(first_non_ascii) = content.bytes().position(|b| !b.is_ascii()) else {
        return Ok(());
    };
    #[cfg(feature = "nfc")]
    {
        let _ = first_non_ascii;
        if crate::nfc::is_nfc(content) {
            return Ok(());
        }
        Err(Error::NotNormalised {
            at: crate::nfc::first_difference(content),
        })
    }
    #[cfg(not(feature = "nfc"))]
    Err(Error::NotNormalised {
        at: first_non_ascii,
    })
}

impl core::fmt::Debug for MemoryStore {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("MemoryStore")
            .field("versions", &self.len())
            .field("screened", &self.screen.is_some())
            .finish()
    }
}

impl MemoryStore {
    /// Set the secret screen run on the content and source of every write. Applies to later writes.
    pub fn set_screen(&mut self, screen: Box<dyn SecretScreen>) {
        self.screen = Some(screen);
    }

    /// Screen `texts`. `Ok(Some(class))` means the screen flagged `class` and `allow` covers it: the caller records
    /// the override once the write has happened.
    fn run_screen(
        &mut self,
        texts: &[&str],
        allow: Option<&SecretOverride>,
        at: Timestamp,
    ) -> Result<Option<&'static str>, Error> {
        if allow.is_some_and(|a| a.by().is_empty()) {
            return Err(Error::Invalid("override"));
        }
        let mut hit = None;
        if let Some(screen) = &self.screen {
            hit = texts.iter().find_map(|t| screen.screen(t));
        }
        match hit {
            None => Ok(None),
            Some(class) if allow.is_some_and(|a| a.class() == class) => Ok(Some(class)),
            Some(class) => {
                self.record(at, Action::Refused, None, "", &format!("secret:{class}"));
                Err(Error::SecretRefused { class })
            }
        }
    }

    fn record(
        &mut self,
        at: Timestamp,
        action: Action,
        id: Option<&ChunkId>,
        actor: &str,
        reason: &str,
    ) {
        self.audit.push(AuditEvent {
            at,
            action,
            id: id.cloned(),
            actor: self.acting.clone().unwrap_or_else(|| actor.to_owned()),
            reason: reason.to_owned(),
        });
    }

    fn record_override(
        &mut self,
        class: Option<&'static str>,
        allow: Option<&SecretOverride>,
        id: &ChunkId,
        at: Timestamp,
    ) {
        if let (Some(class), Some(allow)) = (class, allow) {
            let reason = format!("secret-override:{class}");
            self.record(at, Action::Overridden, Some(id), allow.by(), &reason);
        }
    }

    /// The lineage, or `Forgotten` / `NotFound` saying why it is not there.
    fn lineage(&self, id: &ChunkId) -> Result<&Vec<Chunk>, Error> {
        match self.lineages.get(id) {
            Some(v) => Ok(v),
            None if self.tombstones.contains_key(id) => Err(Error::Forgotten),
            None => Err(Error::NotFound),
        }
    }

    /// The audit log, oldest first. It never holds content.
    #[must_use]
    pub fn audit(&self) -> &[AuditEvent] {
        &self.audit
    }

    /// The tombstone of a forgotten lineage, if it is currently forgotten.
    #[must_use]
    pub fn tombstone(&self, id: &ChunkId) -> Option<&Tombstone> {
        self.tombstones.get(id)
    }

    /// Whether a link's target is still stored.
    #[must_use]
    pub fn link_target(&self, link: &Link) -> LinkTarget {
        if self.lineages.contains_key(&link.to) {
            LinkTarget::Present
        } else {
            LinkTarget::Removed
        }
    }

    /// Whether a chunk derived from something later forgotten or purged is flagged for review.
    ///
    /// # Errors
    /// `NotFound` or `Forgotten`.
    pub fn needs_review(&self, id: &ChunkId) -> Result<bool, Error> {
        self.lineage(id)?;
        Ok(self.review.contains(id))
    }

    /// Every string the store holds, for tests that prove content is gone. Not for production use.
    #[doc(hidden)]
    #[must_use]
    pub fn dump_all_text(&self) -> String {
        format!(
            "{:?}{:?}{:?}{:?}{:?}{:?}{:?}{:?}{:?}",
            self.lineages,
            self.links,
            self.tombstones,
            self.review,
            self.worth,
            self.trust,
            self.shares,
            self.remote_links,
            self.audit
        )
    }

    /// Mark a chunk archived: kept, out of retrieval. New versions stay archived.
    ///
    /// # Errors
    /// `NotFound`, `Forgotten`, or `BadState` if already archived.
    pub fn archive(
        &mut self,
        id: &ChunkId,
        actor: &str,
        reason: &str,
        at: Timestamp,
    ) -> Result<(), Error> {
        if self
            .lineage(id)?
            .last()
            .is_some_and(|c| c.status == Status::Archived)
        {
            return Err(Error::BadState("already archived"));
        }
        if let Some(v) = self.lineages.get_mut(id) {
            for c in v {
                c.status = Status::Archived;
            }
        }
        self.record(at, Action::Archive, Some(id), actor, reason);
        Ok(())
    }

    /// Remove a chunk's content (every version), its source, its hash and its outgoing links, leaving a minimal
    /// tombstone. Links pointing at it are removed too, as of 0.5.0 (a forgotten chunk keeps no relations; an import skips a link
    /// whose target is missing, so a file made before still imports); chunks derived from it are flagged for review.
    ///
    /// # Errors
    /// `NotFound`, or `Forgotten` if it is already forgotten.
    pub fn forget(
        &mut self,
        id: &ChunkId,
        actor: &str,
        reason: &str,
        keyed_hash: Option<&str>,
        at: Timestamp,
    ) -> Result<Removed, Error> {
        let removed = self.lineage(id)?;
        let tombstone = Tombstone {
            id: id.clone(),
            collection: removed
                .first()
                .map(|c| c.collection.clone())
                .unwrap_or_default(),
            versions_removed: u32::try_from(removed.len()).unwrap_or(u32::MAX),
            at,
            actor: actor.to_owned(),
            reason: reason.to_owned(),
            keyed_hash: keyed_hash.map(str::to_owned),
        };
        self.lineages.remove(id);
        self.links.remove(id);
        self.worth.retain(|(chunk, _, _), _| chunk != id);
        self.trust.retain(|(chunk, _, _), _| chunk != id);
        self.shares.retain(|(_, chunk), _| chunk != id);
        self.remote_links.remove(id);
        self.pins.remove(id);
        self.flag_derived_from(id);
        self.remove_inbound_links(id);
        self.tombstones.insert(id.clone(), tombstone);
        self.record(at, Action::Forget, Some(id), actor, reason);
        Ok(Removed::Unretrievable)
    }

    /// Delete every link other chunks made to `id`: a removed chunk keeps no relations. Run after
    /// [`flag_derived_from`](Self::flag_derived_from), which reads those links.
    fn remove_inbound_links(&mut self, id: &ChunkId) {
        for list in self.links.values_mut() {
            list.retain(|l| &l.to != id);
        }
        self.links.retain(|_, list| !list.is_empty());
    }

    fn flag_derived_from(&mut self, id: &ChunkId) {
        let derived: Vec<ChunkId> = self
            .links
            .values()
            .flatten()
            .filter(|l| l.kind == LinkKind::DerivedFrom && &l.to == id)
            .map(|l| l.from.clone())
            .collect();
        self.review.extend(derived);
    }

    /// Remove everything about a chunk, including its tombstone. Needs a [`PersonAuthority`].
    ///
    /// # Errors
    /// `NotFound` if there is neither a chunk nor a tombstone.
    pub fn purge(
        &mut self,
        id: &ChunkId,
        authority: &PersonAuthority,
        at: Timestamp,
    ) -> Result<(), Error> {
        if !self.lineages.contains_key(id) && !self.tombstones.contains_key(id) {
            return Err(Error::NotFound);
        }
        self.lineages.remove(id);
        self.links.remove(id);
        self.worth.retain(|(chunk, _, _), _| chunk != id);
        self.trust.retain(|(chunk, _, _), _| chunk != id);
        self.shares.retain(|(_, chunk), _| chunk != id);
        self.remote_links.remove(id);
        self.pins.remove(id);
        self.flag_derived_from(id);
        self.remove_inbound_links(id);
        self.tombstones.remove(id);
        self.record(at, Action::Purge, Some(id), authority.how(), "");
        Ok(())
    }

    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of chunk versions held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lineages.values().map(Vec::len).sum()
    }

    /// True when nothing is stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lineages.is_empty()
    }

    /// Cap the content size of `collection` in bytes. Applies to later writes.
    pub fn set_byte_cap(&mut self, collection: &str, bytes: usize) {
        self.caps.insert(collection.to_owned(), bytes);
    }

    fn check_cap(&self, collection: &str, content: &str) -> Result<(), Error> {
        match self.caps.get(collection) {
            Some(&cap) if content.len() > cap => Err(Error::TooLarge {
                measured: content.len(),
                cap,
            }),
            _ => Ok(()),
        }
    }

    /// Store a new chunk as version 1 of a new lineage.
    ///
    /// # Errors
    /// `Invalid`, `NotNormalised`, `TooLarge`, or `Conflict` when the same text already exists in the collection.
    pub fn put(&mut self, new: NewChunk, at: Timestamp) -> Result<ChunkRef, Error> {
        self.put_inner(new, None, at)
    }

    /// [`put`](Self::put), allowing text the screen flags as the class `allow` names. Audited.
    ///
    /// # Errors
    /// As `put`; `Invalid("override")` if `allow` names nobody; `SecretRefused` if the flagged class differs.
    pub fn put_overriding(
        &mut self,
        new: NewChunk,
        allow: &SecretOverride,
        at: Timestamp,
    ) -> Result<ChunkRef, Error> {
        self.put_inner(new, Some(allow), at)
    }

    fn put_inner(
        &mut self,
        new: NewChunk,
        allow: Option<&SecretOverride>,
        at: Timestamp,
    ) -> Result<ChunkRef, Error> {
        if new.collection.is_empty() {
            return Err(Error::Invalid("collection"));
        }
        if new.kind.is_empty() {
            return Err(Error::Invalid("kind"));
        }
        check_text(&new.content)?;
        self.check_cap(&new.collection, &new.content)?;
        let overridden = self.run_screen(&[&new.content, &new.source], allow, at)?;
        let chunk = Chunk::first_version(new, at)?;
        let id = chunk.id.clone();
        if let Some(existing) = self.lineages.get(&id) {
            return Err(Error::Conflict {
                expected: 0,
                found: u32::try_from(existing.len()).unwrap_or(u32::MAX),
            });
        }
        // The audit log names the origin class, never the free-text source (which may hold a URL or a name).
        let actor = format!("{:?}", chunk.origin);
        self.lineages.insert(id.clone(), vec![chunk]);
        self.tombstones.remove(&id);
        self.record(at, Action::Put, Some(&id), &actor, "");
        self.record_override(overridden, allow, &id, at);
        Ok(ChunkRef { id, version: 1 })
    }

    /// Append a new version of an existing lineage; the old version stays readable.
    ///
    /// # Errors
    /// `NotFound`, `NotNormalised`, `TooLarge`, `Invalid`, or `Conflict` when the text is unchanged.
    pub fn supersede(
        &mut self,
        id: &ChunkId,
        content: &str,
        origin: Origin,
        source: &str,
        at: Timestamp,
    ) -> Result<ChunkRef, Error> {
        self.supersede_inner(id, content, origin, source, None, at)
    }

    /// [`supersede`](Self::supersede), allowing text the screen flags as the class `allow` names. Audited.
    ///
    /// # Errors
    /// As `supersede`; `Invalid("override")` if `allow` names nobody; `SecretRefused` if the class differs.
    pub fn supersede_overriding(
        &mut self,
        id: &ChunkId,
        content: &str,
        origin: Origin,
        source: &str,
        allow: &SecretOverride,
        at: Timestamp,
    ) -> Result<ChunkRef, Error> {
        self.supersede_inner(id, content, origin, source, Some(allow), at)
    }

    fn supersede_inner(
        &mut self,
        id: &ChunkId,
        content: &str,
        origin: Origin,
        source: &str,
        allow: Option<&SecretOverride>,
        at: Timestamp,
    ) -> Result<ChunkRef, Error> {
        check_text(content)?;
        let current = self.lineage(id)?.last().ok_or(Error::NotFound)?.clone();
        self.check_cap(&current.collection, content)?;
        let overridden = self.run_screen(&[content, source], allow, at)?;
        let next = current.next_version(content, origin, source, at)?;
        let version = next.version;
        if let Some(v) = self.lineages.get_mut(id) {
            v.push(next);
        }
        self.record(at, Action::Supersede, Some(id), &format!("{origin:?}"), "");
        self.record_override(overridden, allow, id, at);
        Ok(ChunkRef {
            id: id.clone(),
            version,
        })
    }

    /// The current (latest) version, archived or not.
    ///
    /// # Errors
    /// `NotFound`, or `Forgotten` if only a tombstone remains.
    pub fn get(&self, id: &ChunkId) -> Result<&Chunk, Error> {
        self.lineage(id)?.last().ok_or(Error::NotFound)
    }

    /// A specific version, from 1.
    ///
    /// # Errors
    /// `NotFound` for an unknown id or version; `Forgotten`.
    pub fn get_version(&self, id: &ChunkId, version: u32) -> Result<&Chunk, Error> {
        let index = usize::try_from(version)
            .ok()
            .and_then(|v| v.checked_sub(1))
            .ok_or(Error::NotFound)?;
        self.lineage(id)?.get(index).ok_or(Error::NotFound)
    }

    /// Every version, oldest first.
    ///
    /// # Errors
    /// `NotFound`, or `Forgotten`.
    pub fn history(&self, id: &ChunkId) -> Result<&[Chunk], Error> {
        self.lineage(id).map(Vec::as_slice)
    }

    /// Link `from` to `to`, attached to `from`'s current version.
    ///
    /// # Errors
    /// `NotFound` if either lineage is unknown; `LinkCycle` for a self-link or a cycle in `part-of` or
    /// `derived-from`; `DuplicateLink` for the same (source, kind, target). A refused link changes nothing.
    pub fn link(
        &mut self,
        from: &ChunkId,
        kind: LinkKind,
        to: &ChunkId,
        at: Timestamp,
    ) -> Result<(), Error> {
        let from_version = self.get(from)?.version;
        self.get(to)?;
        if from == to {
            return Err(Error::LinkCycle);
        }
        let out = self.links.get(from).map_or(&[][..], Vec::as_slice);
        if out.iter().any(|l| l.kind == kind && &l.to == to) {
            return Err(Error::DuplicateLink);
        }
        if matches!(kind, LinkKind::PartOf | LinkKind::DerivedFrom) {
            let mut next = |node: &ChunkId| -> Result<Vec<ChunkId>, Error> {
                Ok(self
                    .links
                    .get(node)
                    .into_iter()
                    .flatten()
                    .filter(|l| l.kind == kind)
                    .map(|l| l.to.clone())
                    .collect())
            };
            if closes_cycle(to, from, &mut next)? {
                return Err(Error::LinkCycle);
            }
        }
        let list = self.links.entry(from.clone()).or_default();
        list.push(Link {
            from: from.clone(),
            from_version,
            kind,
            to: to.clone(),
            created_at: at,
        });
        list.sort_by(|a, b| (a.kind, &a.to).cmp(&(b.kind, &b.to)));
        self.record(at, Action::Link, Some(from), "", &format!("{kind:?}"));
        Ok(())
    }

    /// Links made from `id`, ordered by (kind, target id).
    ///
    /// # Errors
    /// `NotFound`.
    pub fn links_from(&self, id: &ChunkId) -> Result<Vec<&Link>, Error> {
        self.get(id)?;
        Ok(self
            .links
            .get(id)
            .map_or_else(Vec::new, |v| v.iter().collect()))
    }

    /// Links pointing at `id`, ordered by (kind, source id).
    ///
    /// # Errors
    /// `NotFound`.
    pub fn links_to(&self, id: &ChunkId) -> Result<Vec<&Link>, Error> {
        self.get(id)?;
        let mut found: Vec<&Link> = self
            .links
            .values()
            .flatten()
            .filter(|l| &l.to == id)
            .collect();
        found.sort_by(|a, b| (a.kind, &a.from).cmp(&(b.kind, &b.from)));
        Ok(found)
    }

    /// The current confidence of `id`, derived from its links (CONTRACT D6): `Contradicted` if anything
    /// contradicts it; else `Corroborated` if some corroborating chunk has a different origin class *and* a
    /// different source; else `Unconfirmed`.
    ///
    /// # Errors
    /// `NotFound`.
    pub fn confidence(&self, id: &ChunkId) -> Result<Confidence, Error> {
        let me = self.get(id)?;
        // Evidence that was forgotten or purged is `None` and counts for nothing.
        let evidence: Vec<(LinkKind, Option<&Chunk>)> = self
            .links
            .get(id)
            .into_iter()
            .flatten()
            .map(|l| (l.kind, self.get(&l.to).ok()))
            .collect();
        Ok(derive_confidence(me, &evidence))
    }
}

impl Reader for MemoryStore {
    fn get(&self, id: &ChunkId) -> Result<Chunk, Error> {
        Self::get(self, id).cloned()
    }
    fn get_version(&self, id: &ChunkId, version: u32) -> Result<Chunk, Error> {
        Self::get_version(self, id, version).cloned()
    }
    fn history(&self, id: &ChunkId) -> Result<Vec<Chunk>, Error> {
        Self::history(self, id).map(<[Chunk]>::to_vec)
    }
    fn links_from(&self, id: &ChunkId) -> Result<Vec<Link>, Error> {
        Self::links_from(self, id).map(|v| v.into_iter().cloned().collect())
    }
    fn links_to(&self, id: &ChunkId) -> Result<Vec<Link>, Error> {
        Self::links_to(self, id).map(|v| v.into_iter().cloned().collect())
    }
    fn confidence(&self, id: &ChunkId) -> Result<Confidence, Error> {
        Self::confidence(self, id)
    }
    fn list(&self, filter: &Filter) -> Result<Vec<ChunkRef>, Error> {
        let mut out = Vec::new();
        for (id, versions) in &self.lineages {
            let confidence = Self::confidence(self, id).unwrap_or(Confidence::Unconfirmed);
            let newest_first = versions.iter().rev();
            for (i, c) in newest_first.enumerate() {
                if i > 0 && !filter.include_superseded {
                    break;
                }
                if filter.matches(c, confidence) {
                    out.push(ChunkRef {
                        id: id.clone(),
                        version: c.version,
                    });
                }
            }
        }
        if let Some(n) = filter.limit {
            out.truncate(n);
        }
        Ok(out)
    }
}

impl MemoryStore {
    /// Make an archived chunk active again (every version).
    ///
    /// # Errors
    /// `NotFound`, `Forgotten`, or `BadState` if already active.
    pub fn unarchive(
        &mut self,
        id: &ChunkId,
        actor: &str,
        reason: &str,
        at: Timestamp,
    ) -> Result<(), Error> {
        if self
            .lineage(id)?
            .last()
            .is_some_and(|c| c.status == Status::Active)
        {
            return Err(Error::BadState("already active"));
        }
        if let Some(v) = self.lineages.get_mut(id) {
            for c in v {
                c.status = Status::Active;
            }
        }
        self.record(at, Action::Unarchive, Some(id), actor, reason);
        Ok(())
    }

    /// Run `f` with every audit entry it appends attributed to `actor`.
    fn acting_as<T>(
        &mut self,
        actor: &Actor,
        f: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if !actor.is_valid() {
            return Err(Error::Invalid("actor"));
        }
        self.acting = Some(actor.label());
        let out = f(self);
        self.acting = None;
        out
    }
}

impl Writer for MemoryStore {
    fn put(&mut self, new: NewChunk, actor: &Actor, at: Timestamp) -> Result<ChunkRef, Error> {
        self.acting_as(actor, |s| Self::put(s, new, at))
    }
    fn supersede(
        &mut self,
        id: &ChunkId,
        content: &str,
        origin: Origin,
        source: &str,
        actor: &Actor,
        at: Timestamp,
    ) -> Result<ChunkRef, Error> {
        self.acting_as(actor, |s| {
            Self::supersede(s, id, content, origin, source, at)
        })
    }
    fn link(
        &mut self,
        from: &ChunkId,
        kind: LinkKind,
        to: &ChunkId,
        actor: &Actor,
        at: Timestamp,
    ) -> Result<(), Error> {
        self.acting_as(actor, |s| Self::link(s, from, kind, to, at))
    }
    fn set_status(
        &mut self,
        id: &ChunkId,
        status: Status,
        actor: &Actor,
        reason: &str,
        at: Timestamp,
    ) -> Result<(), Error> {
        self.acting_as(actor, |s| match status {
            Status::Archived => Self::archive(s, id, "", reason, at),
            Status::Active => Self::unarchive(s, id, "", reason, at),
        })
    }
    fn note(
        &mut self,
        id: &ChunkId,
        actor: &Actor,
        reason: &str,
        at: Timestamp,
    ) -> Result<(), Error> {
        self.acting_as(actor, |s| {
            s.lineage(id)?;
            s.record(at, Action::Note, Some(id), "", reason);
            Ok(())
        })
    }
    fn forget(
        &mut self,
        id: &ChunkId,
        actor: &Actor,
        reason: &str,
        keyed_hash: Option<&str>,
        at: Timestamp,
    ) -> Result<Removed, Error> {
        self.acting_as(actor, |s| Self::forget(s, id, "", reason, keyed_hash, at))
    }
    fn purge(
        &mut self,
        id: &ChunkId,
        authority: &PersonAuthority,
        at: Timestamp,
    ) -> Result<(), Error> {
        Self::purge(self, id, authority, at)
    }
}

impl WorthStore for MemoryStore {
    fn record_worth(
        &mut self,
        id: &ChunkId,
        worth: &Worth,
        now: Timestamp,
    ) -> Result<WorthSnapshot, Error> {
        let head = self.lineage(id)?.last().ok_or(Error::NotFound)?.version;
        if worth.version() == 0 || worth.version() > head {
            return Err(Error::Invalid("worth version"));
        }
        let snapshot = WorthSnapshot::new(id, worth, now);
        self.worth.insert(
            (id.clone(), worth.version(), WORTH_MODEL.to_owned()),
            snapshot.clone(),
        );
        Ok(snapshot)
    }

    fn worth_snapshots(&self, id: &ChunkId) -> Result<Vec<WorthSnapshot>, Error> {
        self.lineage(id)?;
        Ok(self
            .worth
            .iter()
            .filter(|((chunk, _, _), _)| chunk == id)
            .map(|(_, snapshot)| snapshot.clone())
            .collect())
    }
}

impl MemoryStore {
    /// List `chunk` in `collection` too, without copying it: a membership, optionally pinned to one version. The chunk
    /// stays in its home collection. Sharing is membership, not visibility. Audited as `share` with the collection.
    ///
    /// # Errors
    /// `NotFound` for an unknown chunk or a collection nothing is homed in (a share never creates a collection),
    /// `Forgotten`, `Invalid("share home")` for the chunk's own collection, `Invalid("share pin")` for a version it has
    /// not reached (or 0), `DuplicateLink` if it is already listed there.
    pub fn share(
        &mut self,
        collection: &str,
        chunk: &ChunkId,
        pin: Option<u32>,
        at: Timestamp,
    ) -> Result<(), Error> {
        let lineage = self.lineage(chunk)?;
        let head = lineage.last().ok_or(Error::NotFound)?.version;
        let home = lineage.last().ok_or(Error::NotFound)?.collection.clone();
        if !self
            .lineages
            .values()
            .any(|v| v.last().is_some_and(|c| c.collection == collection))
        {
            return Err(Error::NotFound);
        }
        if home == collection {
            return Err(Error::Invalid("share home"));
        }
        if pin.is_some_and(|v| v == 0 || v > head) {
            return Err(Error::Invalid("share pin"));
        }
        let key = (collection.to_owned(), chunk.clone());
        if self.shares.contains_key(&key) {
            return Err(Error::DuplicateLink);
        }
        self.shares.insert(
            key,
            Share {
                collection: collection.to_owned(),
                chunk: chunk.clone(),
                pin,
                at,
            },
        );
        self.record(at, Action::Share, Some(chunk), "", collection);
        Ok(())
    }

    /// Remove `chunk`'s listing in `collection`. The chunk and its other shares are untouched. Audited.
    ///
    /// # Errors
    /// `NotFound` if it is not listed there.
    pub fn unshare(
        &mut self,
        collection: &str,
        chunk: &ChunkId,
        at: Timestamp,
    ) -> Result<(), Error> {
        self.shares
            .remove(&(collection.to_owned(), chunk.clone()))
            .ok_or(Error::NotFound)?;
        self.record(at, Action::Unshare, Some(chunk), "", collection);
        Ok(())
    }

    /// This store's graph id: minted on first use from the process id, the clock and a counter, so no two stores in
    /// one process share one and a store keeps its id for its whole life. (A `MemoryStore` lives only as long as the
    /// process, so the id need not survive a restart.)
    #[must_use]
    pub fn graph_id(&self) -> GraphId {
        static MINTED: AtomicU64 = AtomicU64::new(0);
        self.graph
            .get_or_init(|| {
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                let mut seed = b"sageant-memory-graph".to_vec();
                seed.extend_from_slice(&std::process::id().to_le_bytes());
                seed.extend_from_slice(&nanos.to_le_bytes());
                seed.extend_from_slice(&MINTED.fetch_add(1, Ordering::Relaxed).to_le_bytes());
                GraphId::from_seed(&seed)
            })
            .clone()
    }

    /// Link `from` (at its current version) to a chunk in another graph, optionally with a stub of what the other
    /// graph said about it; the stub goes through the secret screen. Audited as `link` with the reason
    /// `remote <kind>`, never the stub or the target.
    ///
    /// # Errors
    /// `Invalid("remote link kind")` for `part-of` and `derived-from`, `Invalid("local address")` when `target` is
    /// in this graph, `NotFound` or `Forgotten` for the source, `DuplicateLink`, `TooLarge` past
    /// [`MAX_REMOTE_LINKS`], `SecretRefused` for a stub the screen flags.
    pub fn link_remote(
        &mut self,
        from: &ChunkId,
        kind: LinkKind,
        target: &Address,
        stub: Option<Stub>,
        at: Timestamp,
    ) -> Result<(), Error> {
        RemoteLink::check_kind(kind)?;
        if target.is_local(&self.graph_id()) {
            return Err(Error::Invalid("local address"));
        }
        let from_version = self.get(from)?.version;
        let held = self.remote_links.get(from).map_or(&[][..], Vec::as_slice);
        if held.iter().any(|l| l.kind == kind && &l.target == target) {
            return Err(Error::DuplicateLink);
        }
        if held.len() >= MAX_REMOTE_LINKS {
            return Err(Error::TooLarge {
                measured: held.len() + 1,
                cap: MAX_REMOTE_LINKS,
            });
        }
        if let Some(stub) = &stub {
            self.run_screen(&[stub.label(), stub.snippet()], None, at)?;
        }
        let list = self.remote_links.entry(from.clone()).or_default();
        list.push(RemoteLink::new(
            from.clone(),
            from_version,
            kind,
            target.clone(),
            stub,
            at,
        ));
        list.sort_by_cached_key(|l| (l.kind, l.target.to_string()));
        self.record(
            at,
            Action::Link,
            Some(from),
            "",
            &format!("remote {}", kind.name()),
        );
        Ok(())
    }

    /// Delete `from`'s link of `kind` to `target` (another graph) together with its stub. Other links and the chunk
    /// are untouched. Audited as `unlink` with the reason `remote <kind>`, never the stub.
    ///
    /// # Errors
    /// `Invalid("local address")` when `target` is in this graph; `NotFound` or `Forgotten` for the source, and
    /// `NotFound` when there is no such link.
    pub fn unlink_remote(
        &mut self,
        from: &ChunkId,
        kind: LinkKind,
        target: &Address,
        at: Timestamp,
    ) -> Result<(), Error> {
        RemoteLink::check_kind(kind)?;
        if target.is_local(&self.graph_id()) {
            return Err(Error::Invalid("local address"));
        }
        self.get(from)?;
        let list = self.remote_links.get_mut(from).ok_or(Error::NotFound)?;
        let at_index = list
            .iter()
            .position(|l| l.kind == kind && &l.target == target)
            .ok_or(Error::NotFound)?;
        list.remove(at_index);
        if list.is_empty() {
            self.remote_links.remove(from);
        }
        self.record(
            at,
            Action::Unlink,
            Some(from),
            "",
            &format!("remote {}", kind.name()),
        );
        Ok(())
    }

    /// Record whether the stub of `from`'s link of `kind` to `target` matches content a host fetched from the other
    /// graph: [`Verified::Yes`] when the SHA-256 of `content` equals the pin and the stub's snippet is in it,
    /// [`Verified::Failed`] when either is not (the stub is kept as it was; it is stale). This store has no network:
    /// the host fetches. The mark says the bytes matched, not that the graph is who the address claims. Checking again
    /// replaces the earlier mark. Audited as a `note` with the reason `remote verify <kind>: <yes|failed>`, never the
    /// stub or the content.
    ///
    /// # Errors
    /// `Invalid("local address")` when `target` is in this graph; `NotFound` or `Forgotten` for the source, and
    /// `NotFound` when there is no such link; `Invalid("unpinned link")` when the target has no pin;
    /// `Invalid("hash algorithm")` when the pin's algorithm cannot be checked; `NotNormalised`.
    pub fn verify_remote_link(
        &mut self,
        from: &ChunkId,
        kind: LinkKind,
        target: &Address,
        content: &str,
        at: Timestamp,
    ) -> Result<Verified, Error> {
        RemoteLink::check_kind(kind)?;
        if target.is_local(&self.graph_id()) {
            return Err(Error::Invalid("local address"));
        }
        self.get(from)?;
        let list = self.remote_links.get_mut(from).ok_or(Error::NotFound)?;
        let link = list
            .iter_mut()
            .find(|l| l.kind == kind && &l.target == target)
            .ok_or(Error::NotFound)?;
        let verified = link.check_fetched(content)?;
        link.verified = verified;
        self.record(
            at,
            Action::Note,
            Some(from),
            "",
            &format!("remote verify {}: {}", kind.name(), verified.name()),
        );
        Ok(verified)
    }

    /// The remote links made from `id`, ordered by (kind, target).
    ///
    /// # Errors
    /// `NotFound` or `Forgotten`.
    pub fn remote_links_from(&self, id: &ChunkId) -> Result<Vec<RemoteLink>, Error> {
        self.get(id)?;
        Ok(self.remote_links.get(id).cloned().unwrap_or_default())
    }

    /// The links from chunks here to `chunk` in `graph`, ordered by (kind, source).
    #[must_use]
    pub fn remote_links_to(&self, graph: &GraphId, chunk: &ChunkId) -> Vec<RemoteLink> {
        let mut links: Vec<RemoteLink> = self
            .remote_links
            .values()
            .flatten()
            .filter(|l| l.target.graph() == graph && l.target.chunk() == chunk)
            .cloned()
            .collect();
        links.sort_by(|a, b| (a.kind, &a.from).cmp(&(b.kind, &b.from)));
        links
    }

    /// The chunks shared into `collection`, ordered by chunk id.
    #[must_use]
    pub fn shares_in(&self, collection: &str) -> Vec<Share> {
        self.shares
            .iter()
            .filter(|((c, _), _)| c == collection)
            .map(|(_, s)| s.clone())
            .collect()
    }

    /// The collections `chunk` is shared into, ordered by name.
    ///
    /// # Errors
    /// `NotFound` or `Forgotten`.
    pub fn shares_of(&self, chunk: &ChunkId) -> Result<Vec<Share>, Error> {
        self.lineage(chunk)?;
        Ok(self
            .shares
            .iter()
            .filter(|((_, id), _)| id == chunk)
            .map(|(_, s)| s.clone())
            .collect())
    }
}

impl TrustStore for MemoryStore {
    fn record_trust(&mut self, snapshot: &TrustSnapshot) -> Result<(), Error> {
        let head = self
            .lineage(snapshot.id())?
            .last()
            .ok_or(Error::NotFound)?
            .version;
        if snapshot.version() > head {
            return Err(Error::Invalid("trust version"));
        }
        self.trust.insert(
            (
                snapshot.id().clone(),
                snapshot.version(),
                snapshot.model_id().to_owned(),
            ),
            snapshot.clone(),
        );
        Ok(())
    }

    fn trust_snapshots(&self, id: &ChunkId) -> Result<Vec<TrustSnapshot>, Error> {
        self.lineage(id)?;
        Ok(self
            .trust
            .iter()
            .filter(|((chunk, _, _), _)| chunk == id)
            .map(|(_, snapshot)| snapshot.clone())
            .collect())
    }
}

impl DecayStore for MemoryStore {
    fn set_budget(&mut self, collection: &str, bytes: Option<u64>) -> Result<(), Error> {
        let Some(bytes) = bytes else {
            self.budgets.remove(collection);
            return Ok(());
        };
        if bytes == 0 {
            return Err(Error::Invalid("budget"));
        }
        check_pin_cap(pinned_bytes(self, &self.pins, collection)?, bytes)?;
        self.budgets.insert(collection.to_owned(), bytes);
        Ok(())
    }

    fn budget(&self, collection: &str) -> Result<Option<u64>, Error> {
        Ok(self.budgets.get(collection).copied())
    }

    fn budgets(&self) -> Result<Vec<(String, u64)>, Error> {
        Ok(self.budgets.iter().map(|(c, b)| (c.clone(), *b)).collect())
    }

    fn pin(&mut self, id: &ChunkId) -> Result<(), Error> {
        let collection = self
            .lineage(id)?
            .last()
            .ok_or(Error::NotFound)?
            .collection
            .clone();
        if let Some(&budget) = self.budgets.get(&collection) {
            let mut pins = self.pins.clone();
            pins.insert(id.clone());
            check_pin_cap(pinned_bytes(self, &pins, &collection)?, budget)?;
        }
        self.pins.insert(id.clone());
        Ok(())
    }

    fn unpin(&mut self, id: &ChunkId) -> Result<(), Error> {
        self.lineage(id)?;
        self.pins.remove(id);
        Ok(())
    }

    fn pins(&self) -> Result<BTreeSet<ChunkId>, Error> {
        Ok(self.pins.clone())
    }
}
