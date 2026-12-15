// SPDX-License-Identifier: MIT OR Apache-2.0
//! X3 mapper (docs/DESIGN-WORTH-AND-TRUST.md section 4.5 item 3). Written before the code. Cases e, g and h are the
//! mapper's to refuse before the evidence tool is called (agreed with pm-ants 2026-11-19); f and the rest are the
//! tool's, shown here only as controls that the mapper hands it the right graph.

use sageant::{ChunkId, LinkKind, MemoryStore, NewChunk, Origin, Timestamp};
use sageant_trust::{ImportedRating, Item, RefusalCase, map_claim};

fn put(s: &mut MemoryStore, text: &str, origin: Origin, source: &str) -> ChunkId {
    s.put(NewChunk::new("c", "k", text, origin, source), Timestamp(1))
        .unwrap()
        .id
}

fn link(s: &mut MemoryStore, from: &ChunkId, kind: LinkKind, to: &ChunkId) {
    s.link(from, kind, to, Timestamp(2)).unwrap();
}

fn chunk(id: &ChunkId) -> Item {
    Item::Chunk(id.clone())
}

/// Order does not matter to a graph, and ids are hashes: compare sorted.
fn sorted(items: &[Item]) -> Vec<Item> {
    let mut v = items.to_vec();
    v.sort();
    v
}

#[test]
fn two_supporters_from_different_sources_are_two_independent_pieces_of_evidence() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let a = put(&mut s, "support a", Origin::Web, "https://a.example");
    let b = put(&mut s, "support b", Origin::Tool, "calc 1.0");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &a);
    link(&mut s, &claim, LinkKind::CorroboratedBy, &b);
    let m = map_claim(&s, &claim).unwrap();
    assert_eq!(sorted(m.supporters()), sorted(&[chunk(&a), chunk(&b)]));
    assert!(m.refusals().is_empty() && m.contradictors().is_empty() && m.revisions().is_empty());
    let c = m.graph().corroborate(m.supporters()).unwrap().value;
    assert_eq!(c.independent_count(), 2);
}

#[test]
fn two_supporters_with_the_same_origin_and_source_count_once() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let a = put(&mut s, "support a", Origin::Web, "https://a.example");
    let b = put(&mut s, "support b", Origin::Web, "https://a.example");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &a);
    link(&mut s, &claim, LinkKind::CorroboratedBy, &b);
    let m = map_claim(&s, &claim).unwrap();
    assert_eq!(m.supporters().len(), 2);
    let c = m.graph().corroborate(m.supporters()).unwrap().value;
    assert_eq!(c.independent_count(), 1);
    // The same source text under another origin is another source.
    let other = put(&mut s, "support c", Origin::Tool, "https://a.example");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &other);
    let m = map_claim(&s, &claim).unwrap();
    let c = m.graph().corroborate(m.supporters()).unwrap().value;
    assert_eq!(c.independent_count(), 2);
}

#[test]
fn supporters_that_share_what_they_derive_from_or_cite_count_once() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let report = put(&mut s, "the agency report", Origin::Web, "agency");
    let a = put(&mut s, "paper a", Origin::Web, "paper-1");
    let b = put(&mut s, "paper b", Origin::Web, "paper-2");
    let c = put(&mut s, "survey", Origin::Tool, "survey-1");
    link(&mut s, &a, LinkKind::DerivedFrom, &report);
    link(&mut s, &b, LinkKind::Cites, &report);
    for x in [&a, &b, &c] {
        link(&mut s, &claim, LinkKind::CorroboratedBy, x);
    }
    let m = map_claim(&s, &claim).unwrap();
    let got = m.graph().corroborate(m.supporters()).unwrap().value;
    assert_eq!(got.independent_count(), 2);
    // `related` and `part-of` are not derivations: with only those, a and b are independent.
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let report = put(&mut s, "the agency report", Origin::Web, "agency");
    let a = put(&mut s, "paper a", Origin::Web, "paper-1");
    let b = put(&mut s, "paper b", Origin::Web, "paper-2");
    link(&mut s, &a, LinkKind::Related, &report);
    link(&mut s, &b, LinkKind::PartOf, &report);
    link(&mut s, &claim, LinkKind::CorroboratedBy, &a);
    link(&mut s, &claim, LinkKind::CorroboratedBy, &b);
    let m = map_claim(&s, &claim).unwrap();
    let got = m.graph().corroborate(m.supporters()).unwrap().value;
    assert_eq!(got.independent_count(), 2);
}

#[test]
fn case_e_evidence_without_a_source_is_not_passed_on() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let good = put(&mut s, "good", Origin::Web, "w");
    let blank = put(&mut s, "no source", Origin::Web, "");
    let spaces = put(&mut s, "spaces", Origin::Tool, "  \t");
    let against = put(&mut s, "against, no source", Origin::Agent, "");
    for x in [&good, &blank, &spaces] {
        link(&mut s, &claim, LinkKind::CorroboratedBy, x);
    }
    link(&mut s, &claim, LinkKind::ContradictedBy, &against);
    let m = map_claim(&s, &claim).unwrap();
    assert_eq!(m.supporters(), [chunk(&good)]);
    assert!(m.contradictors().is_empty());
    let cases: Vec<_> = m
        .refusals()
        .iter()
        .map(|r| (r.case(), r.target().cloned(), r.kind()))
        .collect();
    assert_eq!(cases.len(), 3);
    for (target, kind) in [
        (&blank, LinkKind::CorroboratedBy),
        (&spaces, LinkKind::CorroboratedBy),
        (&against, LinkKind::ContradictedBy),
    ] {
        assert!(
            cases.contains(&(RefusalCase::MissingSource, Some(target.clone()), Some(kind))),
            "{cases:?}"
        );
    }
    assert!(
        m.refusals()
            .iter()
            .all(|r| r.reason() == "the evidence has no source")
    );
}

#[test]
fn case_h_a_contradiction_by_the_claims_own_source_is_a_revision_not_a_contradiction() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "earlier view", Origin::User, "me");
    let own = put(&mut s, "my later view", Origin::User, "me");
    let other_source = put(&mut s, "someone else", Origin::User, "you");
    let other_origin = put(&mut s, "a tool with the same text", Origin::Tool, "me");
    for x in [&own, &other_source, &other_origin] {
        link(&mut s, &claim, LinkKind::ContradictedBy, x);
    }
    let m = map_claim(&s, &claim).unwrap();
    assert_eq!(m.revisions(), std::slice::from_ref(&own));
    assert_eq!(
        sorted(m.contradictors()),
        sorted(&[chunk(&other_source), chunk(&other_origin)])
    );
    assert!(m.refusals().is_empty());
}

#[test]
fn case_h_does_not_touch_support_from_the_same_source() {
    // Same-source support is the evidence tool's to refuse (case a); the mapper passes it on.
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "claim", Origin::User, "me");
    let own = put(&mut s, "my other note", Origin::User, "me");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &own);
    let m = map_claim(&s, &claim).unwrap();
    assert_eq!(m.supporters(), [chunk(&own)]);
    assert!(m.revisions().is_empty());
}

#[test]
fn case_g_an_imported_rating_enters_as_evidence_with_its_own_source_never_as_a_level() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let local = put(&mut s, "local support", Origin::Web, "w");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &local);
    let mut m = map_claim(&s, &claim).unwrap();
    m.import_rating(&ImportedRating::new(
        &claim,
        "graph-b/alice",
        "well-corroborated",
    ))
    .unwrap();
    let imported = Item::Imported {
        from: "graph-b/alice".to_owned(),
        about: claim.clone(),
    };
    assert_eq!(
        sorted(m.supporters()),
        sorted(&[chunk(&local), imported.clone()])
    );
    assert_eq!(m.source_of(&imported), Some("import/graph-b/alice"));
    assert_eq!(m.source_of(&chunk(&local)), Some("Web/w"));
    assert_eq!(m.source_of(&chunk(&claim)), Some(m.source()));
    assert_eq!(m.source(), "User/me");
    // It is one more independent piece of evidence, and it carries no level into the graph.
    let c = m.graph().corroborate(m.supporters()).unwrap().value;
    assert_eq!(c.independent_count(), 2);
    assert_eq!(m.imported()[0].claimed(), "well-corroborated");
    // The same remote saying it twice is one voice.
    let again = m.import_rating(&ImportedRating::new(&claim, "graph-b/alice", "low"));
    assert_eq!(again.unwrap_err().case(), RefusalCase::DuplicateImport);
    assert_eq!(m.supporters().len(), 2);
    // A rating with no source is refused like any evidence without one.
    let nameless = m.import_rating(&ImportedRating::new(&claim, " ", "low"));
    assert_eq!(nameless.unwrap_err().case(), RefusalCase::MissingSource);
    // A rating about another claim is not evidence for this one.
    let elsewhere = put(&mut s, "elsewhere", Origin::User, "me");
    let wrong = m.import_rating(&ImportedRating::new(&elsewhere, "graph-b/alice", "low"));
    assert_eq!(wrong.unwrap_err().case(), RefusalCase::WrongClaim);
}

#[test]
fn evidence_from_a_removed_chunk_is_not_passed_on() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let gone = put(&mut s, "to forget", Origin::Web, "w1");
    let kept = put(&mut s, "to keep", Origin::Web, "w2");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &gone);
    link(&mut s, &claim, LinkKind::CorroboratedBy, &kept);
    s.forget(&gone, "t", "", None, Timestamp(3)).unwrap();
    let m = map_claim(&s, &claim).unwrap();
    assert_eq!(m.supporters(), [chunk(&kept)]);
    assert_eq!(m.refusals().len(), 1);
    assert_eq!(m.refusals()[0].case(), RefusalCase::Removed);
    assert_eq!(m.refusals()[0].target(), Some(&gone));
    assert_eq!(
        m.refusals()[0].reason(),
        "the evidence was forgotten or purged"
    );
    assert_eq!(m.refusals()[0].kind(), Some(LinkKind::CorroboratedBy));
}

#[test]
fn an_unknown_or_forgotten_claim_is_an_error_and_mapping_changes_nothing() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let before = s.audit().len();
    map_claim(&s, &claim).unwrap();
    assert_eq!(s.audit().len(), before);
    s.forget(&claim, "t", "", None, Timestamp(3)).unwrap();
    assert_eq!(map_claim(&s, &claim).err(), Some(sageant::Error::Forgotten));
}

#[test]
fn the_mapping_is_the_same_every_time() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    for (i, name) in ["x", "y", "z"].iter().enumerate() {
        let c = put(&mut s, &format!("support {i}"), Origin::Web, name);
        link(&mut s, &claim, LinkKind::CorroboratedBy, &c);
    }
    let a = map_claim(&s, &claim).unwrap();
    let b = map_claim(&s, &claim).unwrap();
    assert_eq!(a.supporters(), b.supporters());
    assert_eq!(a.source(), b.source());
}

#[test]
fn debug_output_names_the_claim_and_the_evidence_and_never_the_text() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "secret claim text", Origin::User, "me");
    let a = put(&mut s, "secret support text", Origin::Web, "w");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &a);
    let shown = format!("{:?}", map_claim(&s, &claim).unwrap());
    assert!(shown.starts_with("MappedClaim"), "{shown}");
    assert!(
        shown.contains(claim.as_str()) && shown.contains(a.as_str()),
        "{shown}"
    );
    assert!(!shown.contains("secret"), "{shown}");
}
