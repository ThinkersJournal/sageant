// SPDX-License-Identifier: MIT OR Apache-2.0
//! X2 on PersistAnt: pins under `p/<chunk id>`, budgets under `b/<collection>`. Written before the code.
//! `MemoryStore` is the reference.

use persistant::registry::Endpoint;
use sageant::{
    Actor, ChunkId, DecayMaintainer, DecayParams, DecayStore, Error, Maintainer, MemoryStore,
    NewChunk, Origin, PersonAuthority, Reader, Timestamp, Writer,
};
use sageant_persistant::PersistStore;

fn open(dir: &std::path::Path) -> PersistStore {
    PersistStore::open("sqlite", &Endpoint::Path(dir.join("sageant.db"))).unwrap()
}

fn who() -> Actor {
    Actor::new("a", "b")
}

fn put(s: &mut dyn Writer, text: &str, at: u64) -> ChunkId {
    s.put(
        NewChunk::new("c", "k", text, Origin::User, "cli"),
        &who(),
        Timestamp(at),
    )
    .unwrap()
    .id
}

/// The same script on any store: what each call answered.
fn script(s: &mut (impl DecayStore + Writer + Reader)) -> Vec<String> {
    let a = put(s, "aaaaaaaaaa", 1);
    let b = put(s, "bbbbbbbbbb", 2);
    let c = put(s, "cccccccccc", 3);
    let mut log = vec![
        format!("{:?}", s.set_budget("c", Some(0))),
        format!("{:?}", s.set_budget("c", Some(30))),
        format!("{:?}", s.pin(&a)),
        format!("{:?}", s.pin(&a)),
        format!("{:?}", s.pin(&b)),
        format!("{:?}", s.set_budget("c", Some(19))),
        format!("{:?}", s.budget("c")),
        format!("{:?}", s.budget("d")),
        format!("{:?}", s.budgets()),
        format!("{:?}", s.pins()),
    ];
    let m = DecayMaintainer::load(s, "c", DecayParams::default(), Timestamp(9))
        .unwrap()
        .unwrap();
    let plan = m.plan(s).unwrap();
    log.push(format!("{plan:?}"));
    log.push(format!(
        "{:?}",
        m.apply(s, &plan, &who(), Timestamp(9)).applied()
    ));
    log.push(format!("{:?}", s.get(&c).map(|c| c.status())));
    log.push(format!("{:?}", s.unpin(&a)));
    log.push(format!("{:?}", s.pins()));
    log.push(format!(
        "{:?}",
        s.forget(&c, &who(), "", None, Timestamp(10))
    ));
    log.push(format!("{:?}", s.pin(&c)));
    log.push(format!("{:?}", s.unpin(&c)));
    log.push(format!("{:?}", s.set_budget("c", None)));
    log.push(format!("{:?}", s.budgets()));
    log
}

#[test]
fn persist_and_memory_answer_alike() {
    let dir = tempfile::tempdir().unwrap();
    let persist = script(&mut open(dir.path()));
    let memory = script(&mut MemoryStore::new());
    assert_eq!(persist, memory);
}

#[test]
fn pins_and_budgets_survive_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let mut p = open(dir.path());
        let id = put(&mut p, "text", 1);
        p.set_budget("c", Some(100)).unwrap();
        p.pin(&id).unwrap();
        id
    };
    let p = open(dir.path());
    assert_eq!(p.budget("c").unwrap(), Some(100));
    assert_eq!(p.pins().unwrap().into_iter().collect::<Vec<_>>(), vec![id]);
}

fn pin_keys(p: &PersistStore) -> usize {
    p.dump_all_for_test()
        .unwrap()
        .iter()
        .filter(|(k, _)| k.starts_with("p/"))
        .count()
}

#[test]
fn forget_and_purge_take_the_pin_record_with_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = open(dir.path());
    let a = put(&mut p, "one", 1);
    let b = put(&mut p, "two", 1);
    p.pin(&a).unwrap();
    p.pin(&b).unwrap();
    assert_eq!(pin_keys(&p), 2); // control: the dump does show pins
    Writer::forget(&mut p, &a, &who(), "", None, Timestamp(2)).unwrap();
    Writer::purge(
        &mut p,
        &b,
        &PersonAuthority::from_person_action("t"),
        Timestamp(2),
    )
    .unwrap();
    assert_eq!(pin_keys(&p), 0);
}

#[test]
fn a_forget_that_lands_before_a_pin_commits_leaves_no_pin() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = open(dir.path());
    let a = put(&mut p, "one", 1);
    let other = open(dir.path());
    let got = p.pin_with_hook_for_test(&a, &|| {
        other.forget(&a, "o", "", None, Timestamp(2)).unwrap();
    });
    assert_eq!(got, Err(Error::Forgotten));
    assert_eq!(pin_keys(&p), 0);
}

#[test]
fn two_writers_cannot_take_the_pins_over_the_cap_together() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = open(dir.path());
    let a = put(&mut p, "aaaaaaaaaa", 1);
    let b = put(&mut p, "bbbbbbbbbb", 1);
    p.set_budget("c", Some(30)).unwrap(); // cap 15: either pin fits, not both
    let other = std::cell::RefCell::new(open(dir.path()));
    let got = p.pin_with_hook_for_test(&a, &|| other.borrow_mut().pin(&b).unwrap());
    assert_eq!(
        got,
        Err(Error::PinCap {
            pinned: 20,
            cap: 15
        })
    );
    assert_eq!(p.pins().unwrap().into_iter().collect::<Vec<_>>(), vec![b]);
}

#[test]
fn a_stored_budget_of_zero_or_not_a_number_is_corrupt_and_one_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let s = open(dir.path());
    // Only a budget above zero can have been written by `set_budget`; anything else in the key is corruption.
    s.put_raw_for_test("b/notes", b"1".to_vec());
    assert_eq!(
        s.budget("notes"),
        Ok(Some(1)),
        "positive control: the smallest valid budget"
    );
    s.put_raw_for_test("b/notes", b"0".to_vec());
    assert_eq!(s.budget("notes"), Err(Error::Corrupt("budget")));
    assert_eq!(s.budgets(), Err(Error::Corrupt("budget")));
    s.put_raw_for_test("b/notes", b"lots".to_vec());
    assert_eq!(s.budget("notes"), Err(Error::Corrupt("budget")));
}
