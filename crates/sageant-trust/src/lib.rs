// SPDX-License-Identifier: MIT OR Apache-2.0
//! Maps a sageant claim onto EpistemologicAnt's evidence graph (ROADMAP X3, `docs/DESIGN-WORTH-AND-TRUST.md` section 4).
//!
//! [`map_claim`] reads one chunk and what it is linked to, and returns an
//! [`EvidenceGraph`] holding the claim, its evidence and everything those
//! derive from or cite, together with the evidence it passes on. The evidence tool then answers the questions it owns:
//! whether two supporters are independent and how many independent pieces there really are. The mapper's own job is to
//! **refuse, before the tool is called**, what must never reach it:
//!
//! - **no source** (case e): evidence whose chunk has a blank source is not passed on, and the refusal says so;
//! - **removed** (case f, at mapping time): evidence whose chunk a store reports as removed is not passed on (a sageant store removes the
//!   links when it forgets or purges a chunk, from 0.5.0, so for those the claim just has less evidence and nothing is reported;
//!   links made to a chunk forgotten under 0.4 or earlier are still there and are reported as removed);
//! - **a rating from another graph** (case g): [`MappedClaim::import_rating`] takes it as one more piece of evidence
//!   whose source is the remote's own, never as a level; the level it claims is kept as text for display only;
//! - **a source contradicting itself** (case h): a `contradicted-by` link to a chunk with the claim's own origin and
//!   source is a revision, listed in [`MappedClaim::revisions`], not a contradiction.
//!
//! Everything else (self-corroboration, shared sources, shared ancestry, mutual citation) is the evidence tool's, and
//! the graph built here is what lets it see them: a `derived-from` or `cites` link is an item's derivation, `related`
//! and `part-of` links are not.
//!
//! A source is `<origin>/<source text>`, so the same text under two origins is two sources. Derived trust levels,
//! stored trust records and their display are not here. Levels are in [`derive_level`]; the owner's defaults are the
//! proposals of the design note, changeable in [`Policy`]. Reads only; no chunk,
//! link or record changes, and no clock or network is used.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

/// The README's examples, compiled and run as doctests so they cannot go stale.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

mod levels;
pub use levels::{Level, Policy, Rating, derive_level};

use std::collections::{BTreeMap, BTreeSet};

use epistemologicant_evidence::EvidenceGraph;
use sageant::{Chunk, ChunkId, Error, LinkKind, Reader};

/// An item of evidence in the graph: a chunk, or a rating that came from another graph.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Item {
    /// A chunk of this store.
    Chunk(ChunkId),
    /// What another graph says about a claim of this one: evidence, with the remote's own source.
    Imported {
        /// The remote source's identity.
        from: String,
        /// The claim it is about.
        about: ChunkId,
    },
}

/// Which rule refused a piece of evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RefusalCase {
    /// The evidence has no source (case e).
    MissingSource,
    /// The evidence's chunk was reported as removed. From 0.5.0 a sageant store removes the links made to a chunk when it forgets it, so this is
    /// reported only for links made to a chunk forgotten under 0.4 or earlier.
    Removed,
    /// An imported rating is about a different claim than the one mapped.
    WrongClaim,
    /// This remote already gave a rating for this claim.
    DuplicateImport,
}

/// A piece of evidence the mapper did not pass on, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    case: RefusalCase,
    kind: Option<LinkKind>,
    target: Option<ChunkId>,
    reason: &'static str,
}

impl Refusal {
    /// The rule.
    #[must_use]
    pub fn case(&self) -> RefusalCase {
        self.case
    }
    /// The kind of link the evidence came on, if it came on one.
    #[must_use]
    pub fn kind(&self) -> Option<LinkKind> {
        self.kind
    }
    /// The chunk the evidence was, if it was one.
    #[must_use]
    pub fn target(&self) -> Option<&ChunkId> {
        self.target.as_ref()
    }
    /// The reason, in words, never content.
    #[must_use]
    pub fn reason(&self) -> &'static str {
        self.reason
    }
}

/// A rating given by another graph about one of this store's claims. It is a claim, not trust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedRating {
    about: ChunkId,
    from: String,
    claimed: String,
}

impl ImportedRating {
    /// `from` says `claimed` about `about`.
    #[must_use]
    pub fn new(about: &ChunkId, from: &str, claimed: &str) -> Self {
        Self {
            about: about.clone(),
            from: from.to_owned(),
            claimed: claimed.to_owned(),
        }
    }
    /// The level the remote claimed, as text. It is never used as a level here.
    #[must_use]
    pub fn claimed(&self) -> &str {
        &self.claimed
    }
}

/// A claim and the evidence the mapper passed on.
pub struct MappedClaim {
    claim: ChunkId,
    source: String,
    graph: EvidenceGraph<Item, String>,
    sources: BTreeMap<Item, String>,
    supporters: Vec<Item>,
    contradictors: Vec<Item>,
    revisions: Vec<ChunkId>,
    refusals: Vec<Refusal>,
    imported: Vec<ImportedRating>,
}

impl core::fmt::Debug for MappedClaim {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("MappedClaim")
            .field("claim", &self.claim)
            .field("supporters", &self.supporters)
            .field("contradictors", &self.contradictors)
            .field("revisions", &self.revisions)
            .field("refusals", &self.refusals)
            .finish_non_exhaustive()
    }
}

impl MappedClaim {
    /// The claim.
    #[must_use]
    pub fn claim(&self) -> &ChunkId {
        &self.claim
    }
    /// The claim's source identity, `<origin>/<source text>`.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }
    /// The graph: the claim, its evidence and what they derive from or cite. Hand `supporters` to the tool's
    /// `corroborate`.
    #[must_use]
    pub fn graph(&self) -> &EvidenceGraph<Item, String> {
        &self.graph
    }
    /// Evidence for the claim, ordered by id.
    #[must_use]
    pub fn supporters(&self) -> &[Item] {
        &self.supporters
    }
    /// Evidence against the claim, ordered by id.
    #[must_use]
    pub fn contradictors(&self) -> &[Item] {
        &self.contradictors
    }
    /// Chunks the claim's own source wrote against it: later views of its own, not contradictions (case h).
    #[must_use]
    pub fn revisions(&self) -> &[ChunkId] {
        &self.revisions
    }
    /// What was not passed on.
    #[must_use]
    pub fn refusals(&self) -> &[Refusal] {
        &self.refusals
    }
    /// The ratings taken from other graphs, as they claimed.
    #[must_use]
    pub fn imported(&self) -> &[ImportedRating] {
        &self.imported
    }
    /// The source identity of an item in the graph, if it is in it.
    #[must_use]
    pub fn source_of(&self, item: &Item) -> Option<&str> {
        self.sources.get(item).map(String::as_str)
    }

    /// Take a rating from another graph as one more piece of evidence for the claim, with the remote as its source
    /// (case g). Nothing here turns it into a level.
    ///
    /// # Errors
    /// A [`Refusal`]: `MissingSource` for a blank remote, `WrongClaim` for another claim, `DuplicateImport` for a
    /// remote that already rated this claim.
    pub fn import_rating(&mut self, rating: &ImportedRating) -> Result<(), Refusal> {
        let refuse = |case, reason| Refusal {
            case,
            kind: None,
            target: Some(rating.about.clone()),
            reason,
        };
        if rating.from.trim().is_empty() {
            return Err(refuse(
                RefusalCase::MissingSource,
                "an imported rating needs the source that gave it",
            ));
        }
        if rating.about != self.claim {
            return Err(refuse(
                RefusalCase::WrongClaim,
                "the rating is about another claim",
            ));
        }
        let item = Item::Imported {
            from: rating.from.clone(),
            about: rating.about.clone(),
        };
        let source = imported_source(&rating.from);
        self.graph
            .add_item(item.clone(), source.clone(), &[])
            .map_err(|_| {
                refuse(
                    RefusalCase::DuplicateImport,
                    "this remote already rated this claim",
                )
            })?;
        self.sources.insert(item.clone(), source);
        self.supporters.push(item);
        self.supporters.sort();
        self.imported.push(rating.clone());
        Ok(())
    }
}

/// `<origin>/<source text>`, or `None` when the source text is blank.
fn identity(chunk: &Chunk) -> Option<String> {
    (!chunk.source().trim().is_empty()).then(|| format!("{:?}/{}", chunk.origin(), chunk.source()))
}

/// The same, with a stand-in for a blank source so a chunk further back in a derivation chain can still be recorded.
/// Two blank sources of one origin then look like one source, which can only make evidence count fewer times.
fn identity_or_unknown(chunk: &Chunk) -> String {
    identity(chunk).unwrap_or_else(|| format!("{:?}/(no source)", chunk.origin()))
}

fn imported_source(from: &str) -> String {
    format!("import/{from}")
}

/// What a chunk derives from or cites: the targets of its outgoing `derived-from` and `cites` links.
fn derivations(reader: &dyn Reader, id: &ChunkId) -> Result<Vec<ChunkId>, Error> {
    let mut out: Vec<ChunkId> = reader
        .links_from(id)?
        .into_iter()
        .filter(|l| matches!(l.kind(), LinkKind::DerivedFrom | LinkKind::Cites))
        .map(|l| l.to().clone())
        .collect();
    out.sort();
    out.dedup();
    Ok(out)
}

/// Record `start` and everything it derives from or cites that still exists.
fn record(
    reader: &dyn Reader,
    graph: &mut EvidenceGraph<Item, String>,
    sources: &mut BTreeMap<Item, String>,
    seen: &mut BTreeSet<ChunkId>,
    start: &ChunkId,
) -> Result<(), Error> {
    let mut todo = vec![start.clone()];
    while let Some(id) = todo.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let chunk = match reader.get(&id) {
            Ok(c) => c,
            // A removed target stays named by whatever cites it, as an opaque origin.
            Err(Error::NotFound | Error::Forgotten) => continue,
            Err(e) => return Err(e),
        };
        let from = derivations(reader, &id)?;
        let items: Vec<Item> = from.iter().cloned().map(Item::Chunk).collect();
        let source = identity_or_unknown(&chunk);
        graph
            .add_item(Item::Chunk(id.clone()), source.clone(), &items)
            .map_err(|_| Error::Corrupt("evidence graph"))?;
        sources.insert(Item::Chunk(id), source);
        todo.extend(from);
    }
    Ok(())
}

/// Map `claim` onto an evidence graph and sort its evidence. Reads only.
///
/// # Errors
/// `NotFound` or `Forgotten` for the claim itself, or whatever the reader reports.
pub fn map_claim(reader: &dyn Reader, claim: &ChunkId) -> Result<MappedClaim, Error> {
    let chunk = reader.get(claim)?;
    let source = identity_or_unknown(&chunk);
    let own = identity(&chunk);
    let mut graph = EvidenceGraph::new();
    let mut sources = BTreeMap::new();
    let mut seen = BTreeSet::new();
    record(reader, &mut graph, &mut sources, &mut seen, claim)?;

    let mut supporters = Vec::new();
    let mut contradictors = Vec::new();
    let mut revisions = Vec::new();
    let mut refusals = Vec::new();
    for link in reader.links_from(claim)? {
        let kind = link.kind();
        if !matches!(kind, LinkKind::CorroboratedBy | LinkKind::ContradictedBy) {
            continue;
        }
        let target = link.to();
        let refuse = |case, reason| Refusal {
            case,
            kind: Some(kind),
            target: Some(target.clone()),
            reason,
        };
        let evidence = match reader.get(target) {
            Ok(c) => c,
            Err(Error::NotFound | Error::Forgotten) => {
                refusals.push(refuse(
                    RefusalCase::Removed,
                    "the evidence was forgotten or purged",
                ));
                continue;
            }
            Err(e) => return Err(e),
        };
        let Some(evidence_source) = identity(&evidence) else {
            refusals.push(refuse(
                RefusalCase::MissingSource,
                "the evidence has no source",
            ));
            continue;
        };
        if kind == LinkKind::ContradictedBy && own.as_deref() == Some(evidence_source.as_str()) {
            revisions.push(target.clone());
            continue;
        }
        record(reader, &mut graph, &mut sources, &mut seen, target)?;
        let list = if kind == LinkKind::CorroboratedBy {
            &mut supporters
        } else {
            &mut contradictors
        };
        list.push(Item::Chunk(target.clone()));
    }
    for list in [&mut supporters, &mut contradictors] {
        list.sort();
        list.dedup();
    }
    revisions.sort();
    revisions.dedup();
    Ok(MappedClaim {
        claim: claim.clone(),
        source,
        graph,
        sources,
        supporters,
        contradictors,
        revisions,
        refusals,
        imported: Vec::new(),
    })
}
