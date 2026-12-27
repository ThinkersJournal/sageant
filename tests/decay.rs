// SPDX-License-Identifier: MIT OR Apache-2.0
//! X2 (docs/DESIGN-WORTH-AND-TRUST.md section 3): owner pins, per-collection budgets and the `DecayMaintainer`.
//! Written before the code. The maintainer only ever archives, and a pinned chunk is never in a plan.

use sageant::{
    Change, ChunkId, DecayMaintainer, DecayParams, DecayStore, Error, LinkKind, Maintainer,
    MemoryStore, NewChunk, Origin, PersonAuthority, Regime, Status, Timestamp, Why, WorthParams,
};

const NOW: Timestamp = Timestamp(1_000);

/// A chunk of exactly `len` bytes, told apart by `tag`.
fn put(s: &mut MemoryStore, tag: char, len: usize, at: u64) -> ChunkId {
    put_in(s, "n", tag, len, at)
}

fn put_in(s: &mut MemoryStore, collection: &str, tag: char, len: usize, at: u64) -> ChunkId {
    s.put(
        NewChunk::new(
            collection,
            "note",
            &tag.to_string().repeat(len),
            Origin::User,
            "cli",
        ),
        Timestamp(at),
    )
    .unwrap()
    .id
}

fn params() -> DecayParams {
    DecayParams::default().with_worth(WorthParams::new(100))
}

fn maintainer(s: &MemoryStore, params: DecayParams) -> DecayMaintainer {
    DecayMaintainer::load(s, "n", params, NOW).unwrap().unwrap()
}

fn archived(plan: &sageant::Plan) -> Vec<ChunkId> {
    plan.steps()
        .iter()
        .map(|step| match step.change() {
            Change::Archive { id } => id.clone(),
            other => panic!("a decay plan only archives, got {other:?}"),
        })
        .collect()
}

#[test]
fn a_collection_without_a_budget_is_never_touched() {
    let mut s = MemoryStore::new();
    put(&mut s, 'a', 500, 1);
    assert!(
        DecayMaintainer::load(&s, "n", params(), NOW)
            .unwrap()
            .is_none()
    );
}

#[test]
fn at_or_below_the_mark_nothing_is_planned_and_above_it_the_oldest_go_down_to_the_target() {
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(100)).unwrap();
    let a = put(&mut s, 'a', 20, 10);
    let b = put(&mut s, 'b', 20, 20);
    let _c = put(&mut s, 'c', 20, 30);
    let d = put(&mut s, 'd', 15, 40); // 75 of 100: at the mark, not over it
    let report = maintainer(&s, params()).report(&s).unwrap();
    assert_eq!(report.regime(), Regime::Comfortable);
    assert_eq!((report.active_bytes(), report.budget()), (75, 100));
    assert!(report.plan().steps().is_empty());

    s.forget(&d, "o", "", None, Timestamp(41)).unwrap();
    let e = put(&mut s, 'e', 16, 50); // 76: over the mark
    let report = maintainer(&s, params()).report(&s).unwrap();
    assert_eq!(report.regime(), Regime::Pressured);
    assert_eq!(report.active_bytes(), 76);
    assert_eq!(report.target_bytes(), 65);
    // Oldest first (equal worth apart from recency): a (56 left) is enough to be at or under 65.
    assert_eq!(archived(report.plan()), vec![a.clone()]);
    assert_eq!(report.bytes_after(), 56);
    let _ = (b, e);
}

#[test]
fn lowest_worth_goes_first_and_ties_break_by_age_then_id() {
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(100)).unwrap();
    let old_linked = put(&mut s, 'a', 30, 10);
    let loner = put(&mut s, 'b', 30, 500);
    let other = put(&mut s, 'c', 30, 500);
    // Loose links raise the worth of the old chunk and of `other`; `loner` has none.
    s.link(&old_linked, LinkKind::Related, &other, Timestamp(20))
        .unwrap();
    let report = maintainer(&s, params()).report(&s).unwrap();
    let plan = archived(report.plan());
    assert_eq!(plan[0], loner);
    assert_eq!(plan.len(), 1); // 90 - 30 = 60, under 65

    // Without the link, the three are ordered by age: the oldest first, then by id.
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(10)).unwrap();
    let x = put(&mut s, 'x', 5, 7);
    let y = put(&mut s, 'y', 5, 7);
    let z = put(&mut s, 'z', 5, 3);
    let plan = archived(&maintainer(&s, params()).plan(&s).unwrap());
    let mut tied = [x, y];
    tied.sort();
    assert_eq!(plan, vec![z, tied[0].clone()]); // 15 -> 5, under 6
}

#[test]
fn the_why_carries_the_worth_and_fill_and_applying_archives_reversibly() {
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(100)).unwrap();
    let a = put(&mut s, 'a', 40, 10);
    put(&mut s, 'b', 40, 900);
    let m = maintainer(&s, params());
    let plan = m.plan(&s).unwrap();
    let worth = sageant::worth_of(&s, &a, NOW, &WorthParams::new(100))
        .unwrap()
        .score_bp();
    assert_eq!(
        plan.steps()[0].why(),
        &Why::Decay {
            worth_bp: worth,
            fill_percent: 80
        }
    );
    assert_eq!(plan.steps()[0].why().label(), "decay");
    let actor = sageant::Actor::new("owner", "cli");
    let out = m.apply(&mut s, &plan, &actor, NOW);
    assert_eq!((out.applied(), out.failed().len()), (1, 0));
    assert_eq!(s.get(&a).unwrap().status(), Status::Archived);
    s.unarchive(&a, "o", "", NOW).unwrap();
    assert_eq!(s.get(&a).unwrap().status(), Status::Active);
}

#[test]
fn a_pinned_chunk_is_never_planned_at_any_fill() {
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(100)).unwrap();
    let a = put(&mut s, 'a', 40, 1);
    let b = put(&mut s, 'b', 40, 900);
    s.pin(&a).unwrap();
    assert_eq!(
        s.pins().unwrap().into_iter().collect::<Vec<_>>(),
        vec![a.clone()]
    );
    put(&mut s, 'c', 200, 950); // far over the emergency mark
    let report = maintainer(&s, params()).report(&s).unwrap();
    assert_eq!(report.regime(), Regime::Emergency);
    let plan = archived(report.plan());
    assert!(!plan.contains(&a));
    assert!(plan.contains(&b));
    assert_eq!(report.pinned_bytes(), 40);
    s.unpin(&a).unwrap();
    assert!(archived(&maintainer(&s, params()).plan(&s).unwrap()).contains(&a));
}

#[test]
fn pins_may_not_exceed_half_of_the_budget() {
    let mut s = MemoryStore::new();
    let a = put(&mut s, 'a', 30, 1);
    let b = put(&mut s, 'b', 21, 2);
    s.set_budget("n", Some(100)).unwrap();
    s.pin(&a).unwrap();
    assert_eq!(
        s.pin(&b),
        Err(Error::PinCap {
            pinned: 51,
            cap: 50
        })
    );
    assert!(!s.pins().unwrap().contains(&b));
    // A budget too small for what is already pinned is refused and leaves the old one.
    assert_eq!(
        s.set_budget("n", Some(59)),
        Err(Error::PinCap {
            pinned: 30,
            cap: 29
        })
    );
    assert_eq!(s.budget("n").unwrap(), Some(100));
    s.set_budget("n", Some(60)).unwrap();
    // Pinning twice is not counted twice, and with no budget there is no cap.
    s.pin(&a).unwrap();
    s.set_budget("n", None).unwrap();
    s.pin(&b).unwrap();
}

#[test]
fn pins_of_another_collection_do_not_count_against_this_one() {
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(100)).unwrap();
    let other = put_in(&mut s, "m", 'm', 80, 1);
    let a = put(&mut s, 'a', 50, 2);
    s.pin(&other).unwrap();
    s.pin(&a).unwrap();
}

#[test]
fn forget_and_purge_drop_the_pin() {
    let mut s = MemoryStore::new();
    let a = put(&mut s, 'a', 3, 1);
    let b = put(&mut s, 'b', 3, 1);
    s.pin(&a).unwrap();
    s.pin(&b).unwrap();
    s.forget(&a, "o", "", None, NOW).unwrap();
    s.purge(&b, &PersonAuthority::from_person_action("t"), NOW)
        .unwrap();
    assert!(s.pins().unwrap().is_empty());
    assert_eq!(s.pin(&a), Err(Error::Forgotten));
    assert_eq!(s.pin(&b), Err(Error::NotFound));
    // The same text put again is a new chunk and is not pinned.
    put(&mut s, 'b', 3, 2);
    assert!(s.pins().unwrap().is_empty());
}

#[test]
fn a_parent_or_source_that_an_active_chunk_depends_on_is_skipped_until_the_dependant_is_planned() {
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(30)).unwrap();
    let parent = put(&mut s, 'p', 10, 1);
    let child = put(&mut s, 'c', 10, 800);
    let free = put(&mut s, 'f', 10, 900);
    s.link(&child, LinkKind::PartOf, &parent, Timestamp(800))
        .unwrap();
    // 30 of 30, target 19: two must go. The parent is worth most here; make sure it cannot go before the child.
    let plan = archived(&maintainer(&s, params()).plan(&s).unwrap());
    let parent_at = plan.iter().position(|i| *i == parent);
    let child_at = plan.iter().position(|i| *i == child);
    assert!(
        parent_at.is_none_or(|p| child_at.is_some_and(|c| c < p)),
        "{plan:?}"
    );
    let _ = free;

    // A source in another collection than its derived chunk is held too.
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(10)).unwrap();
    let source = put(&mut s, 's', 10, 1);
    let derived = put_in(&mut s, "m", 'd', 5, 2);
    s.link(&derived, LinkKind::DerivedFrom, &source, Timestamp(2))
        .unwrap();
    assert!(
        maintainer(&s, params())
            .plan(&s)
            .unwrap()
            .steps()
            .is_empty()
    );
    s.archive(&derived, "o", "", NOW).unwrap();
    assert_eq!(
        archived(&maintainer(&s, params()).plan(&s).unwrap()),
        vec![source]
    );
}

#[test]
fn recent_inflow_lowers_the_target_to_leave_room_for_it() {
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(100)).unwrap();
    put(&mut s, 'a', 30, 1);
    put(&mut s, 'b', 10, 2);
    put(&mut s, 'c', 40, 990); // 40 bytes written in the last 100
    let report = maintainer(&s, params().with_inflow_window(100))
        .report(&s)
        .unwrap();
    assert_eq!(report.inflow_bytes(), 40);
    assert_eq!(report.target_bytes(), 60); // min(65, 100 - 40)
    let without = maintainer(&s, params()).report(&s).unwrap();
    assert_eq!((without.inflow_bytes(), without.target_bytes()), (0, 65));
}

#[test]
fn marks_out_of_order_are_refused_so_a_pass_cannot_flap() {
    assert!(DecayParams::new(75, 65, 95).is_ok());
    for (mark, target, emergency) in [
        (75, 75, 95),
        (75, 80, 95),
        (75, 0, 95),
        (95, 65, 95),
        (75, 65, 100),
    ] {
        assert_eq!(
            DecayParams::new(mark, target, emergency),
            Err(Error::Invalid("decay marks")),
            "{mark} {target} {emergency}"
        );
    }
}

#[test]
fn a_filled_store_under_steady_inflow_stays_at_or_under_budget_and_loses_nothing() {
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(200)).unwrap();
    let mut all = Vec::new();
    for i in 0..60u8 {
        let at = 10 + u64::from(i);
        all.push(put(&mut s, char::from(b'0' + i), 10, at));
        let m = maintainer(&s, params());
        let first = m.plan(&s).unwrap();
        assert_eq!(first, m.plan(&s).unwrap(), "deterministic");
        let out = m.apply(
            &mut s,
            &first,
            &sageant::Actor::new("o", "t"),
            Timestamp(at),
        );
        assert!(out.failed().is_empty());
        assert!(maintainer(&s, params()).report(&s).unwrap().active_bytes() <= 200);
    }
    assert!(all.iter().all(|id| s.get(id).is_ok()));
    assert!(
        all.iter()
            .any(|id| s.get(id).unwrap().status() == Status::Archived)
    );
}

#[test]
fn a_budget_reads_back_and_lists_in_collection_order() {
    let mut s = MemoryStore::new();
    s.set_budget("z", Some(9)).unwrap();
    s.set_budget("a", Some(5)).unwrap();
    assert_eq!(s.set_budget("a", Some(0)), Err(Error::Invalid("budget")));
    assert_eq!(
        s.budgets().unwrap(),
        vec![("a".to_owned(), 5), ("z".to_owned(), 9)]
    );
    s.set_budget("z", None).unwrap();
    assert_eq!(s.budget("z").unwrap(), None);
}

#[test]
fn the_default_worth_half_life_is_thirty_days_in_milliseconds() {
    assert_eq!(DecayParams::default().worth().half_life(), 2_592_000_000);
}

#[test]
fn the_inflow_window_counts_from_its_first_instant_and_is_off_at_zero() {
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(100)).unwrap();
    put(&mut s, 'a', 12, 899); // just before a window of 100 ending at 1000
    put(&mut s, 'b', 7, 900); // the first instant inside it
    put(&mut s, 'c', 3, 1_000); // at `now`: off means off, even here
    let on = maintainer(&s, params().with_inflow_window(100))
        .report(&s)
        .unwrap();
    assert_eq!(on.inflow_bytes(), 10);
    let off = maintainer(&s, params()).report(&s).unwrap();
    assert_eq!(off.inflow_bytes(), 0);
}

#[test]
fn a_pass_stops_when_it_reaches_the_target_exactly() {
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(100)).unwrap();
    let small = put(&mut s, 'a', 11, 1);
    put(&mut s, 'b', 65, 2); // 76 of 100; archiving `a` leaves exactly 65
    let report = maintainer(&s, params()).report(&s).unwrap();
    assert_eq!(archived(report.plan()), vec![small]);
    assert_eq!(report.bytes_after(), report.target_bytes());
}

#[test]
fn only_part_of_and_derived_from_hold_a_chunk_back() {
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(10)).unwrap();
    let cited = put(&mut s, 'a', 10, 1);
    let citing = put_in(&mut s, "m", 'b', 5, 2);
    s.link(&citing, LinkKind::Cites, &cited, Timestamp(2))
        .unwrap();
    s.link(&citing, LinkKind::Related, &cited, Timestamp(2))
        .unwrap();
    assert_eq!(
        archived(&maintainer(&s, params()).plan(&s).unwrap()),
        vec![cited]
    );
}

/// Design note section 7 (X4): a remote link changes no `maintain` result. The chunk the plan would archive first keeps
/// its place in the plan however many links into other graphs it carries, since those are claims, not neighbours.
#[test]
fn remote_links_do_not_change_what_maintain_plans() {
    use sageant::{Address, GraphId, Pin, Stub};
    let mut s = MemoryStore::new();
    s.set_budget("n", Some(100)).unwrap();
    let a = put(&mut s, 'a', 40, 1);
    let b = put(&mut s, 'b', 40, 2);
    let c = put(&mut s, 'c', 40, 3);
    let before = archived(&maintainer(&s, params()).plan(&s).unwrap());
    assert!(!before.is_empty(), "120 of 100 bytes must plan an archive");
    let victim = before[0].clone();
    assert!([&a, &b, &c].contains(&&victim));
    for (i, kind) in [
        LinkKind::Cites,
        LinkKind::Related,
        LinkKind::CorroboratedBy,
        LinkKind::ContradictedBy,
    ]
    .into_iter()
    .enumerate()
    {
        let far = sageant::sha256_hex(format!("far{i}").as_bytes());
        let target = Address::new(
            GraphId::from_seed(b"other"),
            ChunkId::parse(&far).unwrap(),
            Some(Pin::sha256(1, &far).unwrap()),
        );
        let stub = Stub::new("their title", "their snippet").unwrap();
        s.link_remote(&victim, kind, &target, Some(stub), Timestamp(5))
            .unwrap();
    }
    assert_eq!(s.remote_links_from(&victim).unwrap().len(), 4);
    let after = archived(&maintainer(&s, params()).plan(&s).unwrap());
    assert_eq!(before, after);
}
