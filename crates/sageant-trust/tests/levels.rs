// SPDX-License-Identifier: MIT OR Apache-2.0
//! X3 levels (docs/DESIGN-WORTH-AND-TRUST.md 4.5 item 2): a claim's level from its source's record and its independent
//! evidence. Written before the code. Starting values are the note's proposals; the owner can change them.

use epistemologicant_record::SourceRecord;
use sageant::{ChunkId, LinkKind, MemoryStore, NewChunk, Origin, Timestamp};
use sageant_trust::{Level, Policy, derive_level, map_claim};

const NOW: i64 = 1_000_000;

fn put(s: &mut MemoryStore, text: &str, origin: Origin, source: &str) -> ChunkId {
    s.put(NewChunk::new("c", "k", text, origin, source), Timestamp(1))
        .unwrap()
        .id
}

fn link(s: &mut MemoryStore, from: &ChunkId, kind: LinkKind, to: &ChunkId) {
    s.link(from, kind, to, Timestamp(2)).unwrap();
}

fn rate(s: &MemoryStore, claim: &ChunkId, policy: &Policy) -> sageant_trust::Rating {
    let record = SourceRecord::new(policy.params());
    derive_level(policy, &record, &map_claim(s, claim).unwrap(), NOW).unwrap()
}

#[test]
fn a_claim_from_an_unknown_source_with_no_evidence_is_unrated_not_a_guess() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::Web, "https://a.example");
    let r = rate(&s, &claim, &Policy::proposed());
    assert_eq!(r.level(), Level::Unrated);
    assert!(
        r.reasons()
            .iter()
            .any(|x| x.contains("too little evidence")),
        "{:?}",
        r.reasons()
    );
}

#[test]
fn the_proposed_values_are_the_notes() {
    let p = Policy::proposed().params();
    assert_eq!(p.baseline, 0.5);
    assert_eq!(p.prior_strength, 4.0);
    assert_eq!(p.half_life, 15_552_000_000); // 180 days in milliseconds
}

#[test]
fn a_source_exactly_at_the_baseline_is_not_poor_and_support_met_by_a_contradiction_is_capped() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::Web, "https://mid.example");
    let policy = Policy::proposed();
    let mut record = SourceRecord::new(policy.params());
    for ok in [true, true, false, false] {
        record.observe(
            "Web/https://mid.example".to_owned(),
            "overall".to_owned(),
            ok,
            NOW,
        );
    }
    let m = map_claim(&s, &claim).unwrap();
    let r = derive_level(&policy, &record, &m, NOW).unwrap();
    assert_eq!(
        r.level(),
        Level::Unproven,
        "reliability is exactly 0.5: {:?}",
        r.reasons()
    );
    // Two supporters against one contradiction: the contradiction caps it at unproven.
    for (t, src) in [("a", "https://a.example"), ("b", "https://b.example")] {
        let x = put(&mut s, t, Origin::Web, src);
        link(&mut s, &claim, LinkKind::CorroboratedBy, &x);
    }
    let c = put(&mut s, "no", Origin::Tool, "calc 1.0");
    link(&mut s, &claim, LinkKind::ContradictedBy, &c);
    let m = map_claim(&s, &claim).unwrap();
    let r = derive_level(&policy, &record, &m, NOW).unwrap();
    assert_eq!(
        (r.independent_supporters(), r.independent_contradictors()),
        (2, 1)
    );
    assert_eq!(r.level(), Level::Unproven);
    let none = rate(&s, &claim, &Policy::proposed());
    assert_eq!(none.independent_contradictors(), 1);
}

#[test]
fn the_owners_day_one_prior_reaches_unproven_and_no_further() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "my note", Origin::User, "me");
    let policy = Policy::proposed().with_configured("User/me");
    let r = rate(&s, &claim, &policy);
    assert_eq!(r.level(), Level::Unproven);
    assert!(
        r.reasons().iter().any(|x| x.contains("configured")),
        "{:?}",
        r.reasons()
    );
    // An unconfigured owner source is unrated like any unknown source.
    assert_eq!(
        rate(&s, &claim, &Policy::proposed()).level(),
        Level::Unrated
    );
}

#[test]
fn independent_corroboration_raises_the_level_and_repeats_from_one_source_count_once() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let a = put(&mut s, "a", Origin::Web, "https://a.example");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &a);
    let p = Policy::proposed();
    assert_eq!(rate(&s, &claim, &p).level(), Level::Corroborated);
    // Two more chunks from the same source add nothing.
    for t in ["a2", "a3"] {
        let x = put(&mut s, t, Origin::Web, "https://a.example");
        link(&mut s, &claim, LinkKind::CorroboratedBy, &x);
    }
    let r = rate(&s, &claim, &p);
    assert_eq!(r.level(), Level::Corroborated, "{:?}", r.reasons());
    assert_eq!(r.independent_supporters(), 1);
    // Two more from different sources make three independent pieces.
    for (t, src) in [("b", "https://b.example"), ("c", "calc 1.0")] {
        let x = put(&mut s, t, Origin::Tool, src);
        link(&mut s, &claim, LinkKind::CorroboratedBy, &x);
    }
    let r = rate(&s, &claim, &p);
    assert_eq!(r.level(), Level::WellCorroborated);
    assert_eq!(r.independent_supporters(), 3);
}

#[test]
fn a_claim_that_lost_evidence_to_forget_reports_the_smaller_independent_count() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let mut kept = Vec::new();
    for (t, src) in [
        ("a", "https://a.example"),
        ("b", "https://b.example"),
        ("c", "calc 1.0"),
    ] {
        let x = put(&mut s, t, Origin::Web, src);
        link(&mut s, &claim, LinkKind::CorroboratedBy, &x);
        kept.push(x);
    }
    let p = Policy::proposed();
    let before = rate(&s, &claim, &p);
    assert_eq!(before.independent_supporters(), 3);
    s.forget(&kept[2], "t", "", None, Timestamp(3)).unwrap();
    let after = rate(&s, &claim, &p);
    assert_eq!(after.independent_supporters(), 2, "{:?}", after.reasons());
    assert!(
        after
            .reasons()
            .iter()
            .any(|r| r.contains("2 independent supporter(s)")),
        "{:?}",
        after.reasons()
    );
    assert!(
        !after.reasons().iter().any(|r| r.contains("3 independent")),
        "the old count must not be reported: {:?}",
        after.reasons()
    );
}

#[test]
fn a_source_corroborating_its_own_claim_counts_nothing_and_says_so() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::Web, "https://a.example");
    let own = put(&mut s, "again", Origin::Web, "https://a.example");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &own);
    let r = rate(&s, &claim, &Policy::proposed());
    assert_eq!(r.level(), Level::Unrated);
    assert_eq!(r.independent_supporters(), 0);
    assert!(
        r.reasons().iter().any(|x| x.contains("own source")),
        "{:?}",
        r.reasons()
    );
}

#[test]
fn independent_contradiction_lowers_the_level() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let c1 = put(&mut s, "no", Origin::Web, "https://a.example");
    link(&mut s, &claim, LinkKind::ContradictedBy, &c1);
    let p = Policy::proposed();
    assert_eq!(rate(&s, &claim, &p).level(), Level::Doubtful);
    let c2 = put(&mut s, "no again", Origin::Tool, "calc 1.0");
    link(&mut s, &claim, LinkKind::ContradictedBy, &c2);
    assert_eq!(rate(&s, &claim, &p).level(), Level::Low);
    assert_eq!(rate(&s, &claim, &p).independent_contradictors(), 2);
    // Support that matches the contradiction does not rescue it.
    let a = put(&mut s, "yes", Origin::Web, "https://b.example");
    let b = put(&mut s, "yes too", Origin::Web, "https://c.example");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &a);
    link(&mut s, &claim, LinkKind::CorroboratedBy, &b);
    assert_eq!(rate(&s, &claim, &p).level(), Level::Doubtful);
}

#[test]
fn a_source_with_a_bad_record_is_doubtful_and_caps_what_corroboration_can_reach() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::Web, "https://bad.example");
    let policy = Policy::proposed();
    let mut record = SourceRecord::new(policy.params());
    for t in 1..=6 {
        record.observe(
            "Web/https://bad.example".to_owned(),
            "overall".to_owned(),
            false,
            t,
        );
    }
    let m = map_claim(&s, &claim).unwrap();
    assert_eq!(
        derive_level(&policy, &record, &m, NOW).unwrap().level(),
        Level::Doubtful
    );
    let a = put(&mut s, "a", Origin::Web, "https://a.example");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &a);
    let m = map_claim(&s, &claim).unwrap();
    let r = derive_level(&policy, &record, &m, NOW).unwrap();
    assert_eq!(r.level(), Level::Unproven, "{:?}", r.reasons());
}

#[test]
fn a_good_record_is_unproven_without_evidence_and_a_record_dated_in_the_future_is_an_error() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::Web, "https://good.example");
    let policy = Policy::proposed();
    let mut record = SourceRecord::new(policy.params());
    for t in 1..=6 {
        record.observe(
            "Web/https://good.example".to_owned(),
            "overall".to_owned(),
            true,
            t,
        );
    }
    let m = map_claim(&s, &claim).unwrap();
    assert_eq!(
        derive_level(&policy, &record, &m, NOW).unwrap().level(),
        Level::Unproven
    );
    record.observe(
        "Web/https://good.example".to_owned(),
        "overall".to_owned(),
        true,
        NOW + 1,
    );
    assert!(derive_level(&policy, &record, &m, NOW).is_err());
}

#[test]
fn the_same_inputs_give_the_same_rating_and_the_order_of_levels_is_fixed() {
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let a = put(&mut s, "a", Origin::Web, "https://a.example");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &a);
    let p = Policy::proposed();
    assert_eq!(rate(&s, &claim, &p), rate(&s, &claim, &p));
    let order = [
        Level::Low,
        Level::Doubtful,
        Level::Unproven,
        Level::Corroborated,
        Level::WellCorroborated,
    ];
    for w in order.windows(2) {
        assert!(w[0].rank() < w[1].rank());
    }
    assert_eq!(Level::Unrated.rank(), None);
    assert_eq!(Level::WellCorroborated.name(), "well-corroborated");
}

#[test]
fn a_rating_becomes_a_snapshot_that_a_store_keeps_and_every_level_name_is_storable() {
    use sageant::TrustStore;
    let mut s = MemoryStore::new();
    let claim = put(&mut s, "the claim", Origin::User, "me");
    let a = put(&mut s, "a", Origin::Web, "https://a.example");
    link(&mut s, &claim, LinkKind::CorroboratedBy, &a);
    let r = rate(&s, &claim, &Policy::proposed());
    let snap = r.snapshot(&claim, 1, Timestamp(NOW as u64)).unwrap();
    assert_eq!(snap.level(), "corroborated");
    assert_eq!((snap.supporters(), snap.contradictors()), (1, 0));
    assert_eq!(snap.reasons(), r.reasons());
    s.record_trust(&snap).unwrap();
    assert_eq!(s.trust_snapshots(&claim).unwrap(), vec![snap]);
    for level in [
        Level::Unrated,
        Level::Low,
        Level::Doubtful,
        Level::Unproven,
        Level::Corroborated,
        Level::WellCorroborated,
    ] {
        assert!(
            sageant::TRUST_LEVELS.contains(&level.name()),
            "{}",
            level.name()
        );
    }
}
