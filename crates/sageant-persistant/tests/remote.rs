// SPDX-License-Identifier: MIT OR Apache-2.0
//! X4 records release: the store's graph id, links to chunks in other graphs, and what forget and purge remove.
//! Written before the code.

use persistant::registry::Endpoint;
use sageant::{
    Address, ChunkId, Error, GraphId, LinkKind, MAX_REMOTE_LINKS, NewChunk, Origin, Pin,
    SecretScreen, Stub, Timestamp,
};
use sageant_persistant::{BASE_FORMAT, PersistStore, STORE_FORMAT, VERIFIED_FORMAT};

fn open(dir: &tempfile::TempDir) -> PersistStore {
    PersistStore::open("sqlite", &Endpoint::Path(dir.path().join("s.db"))).unwrap()
}

fn put(p: &PersistStore, text: &str) -> ChunkId {
    p.put(
        NewChunk::new("c", "k", text, Origin::User, "cli"),
        Timestamp(1),
    )
    .unwrap()
    .id
}

fn remote(seed: &[u8], chunk: &str) -> Address {
    Address::new(
        GraphId::from_seed(seed),
        ChunkId::parse(&sageant::sha256_hex(chunk.as_bytes())).unwrap(),
        Some(Pin::sha256(1, &sageant::sha256_hex(chunk.as_bytes())).unwrap()),
    )
}

struct Flag;
impl SecretScreen for Flag {
    fn screen(&self, text: &str) -> Option<&'static str> {
        text.contains("SECRET-VALUE").then_some("test-class")
    }
}

#[test]
fn a_store_mints_its_graph_id_once_and_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let a = open(&dir).graph_id().unwrap();
    assert_eq!(a, open(&dir).graph_id().unwrap(), "stable across opens");
    let other = tempfile::tempdir().unwrap();
    assert_ne!(
        a,
        open(&other).graph_id().unwrap(),
        "another store, another id"
    );
    assert_eq!(GraphId::parse(a.as_str()).unwrap(), a);
    let raw = open(&dir).dump_all_for_test().unwrap();
    assert!(
        raw.iter()
            .any(|(k, v)| k == "m/graph" && v == a.as_str().as_bytes())
    );
}

#[test]
fn opening_and_reading_the_graph_id_of_a_fresh_store_leaves_no_chunk_or_audit() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    p.graph_id().unwrap();
    assert!(p.audit().unwrap().is_empty());
}

#[test]
fn a_remote_link_is_stored_read_back_and_found_from_the_target() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    let t = remote(b"them", "theirs");
    let stub = Stub::new("Their title", "Their snippet").unwrap();
    p.link_remote(&a, LinkKind::Cites, &t, Some(stub.clone()), Timestamp(5))
        .unwrap();
    let from = p.remote_links_from(&a).unwrap();
    assert_eq!(from.len(), 1);
    assert_eq!(from[0].target(), &t);
    assert_eq!(from[0].stub(), Some(&stub));
    assert_eq!(from[0].from_version(), 1);
    assert_eq!(from[0].created_at(), Timestamp(5));
    let to = p.remote_links_to(t.graph(), t.chunk()).unwrap();
    assert_eq!(to, from, "the reverse entry reads the same record");
    assert!(
        p.links_from(&a).unwrap().is_empty(),
        "local links are untouched"
    );
}

#[test]
fn the_format_marker_rises_to_the_newest_only_when_a_remote_link_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    assert_eq!(
        p.store_format().unwrap(),
        Some(BASE_FORMAT),
        "plain stores stay readable by 0.4.5"
    );
    p.link_remote(
        &a,
        LinkKind::Related,
        &remote(b"them", "x"),
        None,
        Timestamp(2),
    )
    .unwrap();
    assert_eq!(p.store_format().unwrap(), Some(STORE_FORMAT));
}

#[test]
fn a_refused_remote_link_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    let t = remote(b"them", "x");
    let before = p.dump_all_for_test().unwrap();
    for kind in [LinkKind::PartOf, LinkKind::DerivedFrom] {
        assert_eq!(
            p.link_remote(&a, kind, &t, None, Timestamp(2)),
            Err(Error::Invalid("remote link kind"))
        );
    }
    let own = Address::new(p.graph_id().unwrap(), a.clone(), None);
    let before = {
        let _ = &before;
        p.dump_all_for_test().unwrap()
    };
    assert_eq!(
        p.link_remote(&a, LinkKind::Cites, &own, None, Timestamp(2)),
        Err(Error::Invalid("local address"))
    );
    let missing = ChunkId::parse(&"7".repeat(64)).unwrap();
    assert_eq!(
        p.link_remote(&missing, LinkKind::Cites, &t, None, Timestamp(2)),
        Err(Error::NotFound)
    );
    assert_eq!(p.dump_all_for_test().unwrap(), before);
    assert_eq!(p.store_format().unwrap(), Some(BASE_FORMAT));
}

#[test]
fn the_same_remote_link_twice_is_a_duplicate_and_a_new_kind_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    let t = remote(b"them", "x");
    p.link_remote(&a, LinkKind::Cites, &t, None, Timestamp(2))
        .unwrap();
    assert_eq!(
        p.link_remote(&a, LinkKind::Cites, &t, None, Timestamp(3)),
        Err(Error::DuplicateLink)
    );
    p.link_remote(&a, LinkKind::Related, &t, None, Timestamp(3))
        .unwrap();
    // The same chunk at another version is the same target: the link names the lineage.
    let other_pin = Address::new(
        t.graph().clone(),
        t.chunk().clone(),
        Some(Pin::sha256(9, &"ee".repeat(32)).unwrap()),
    );
    assert_eq!(
        p.link_remote(&a, LinkKind::Cites, &other_pin, None, Timestamp(4)),
        Err(Error::DuplicateLink)
    );
}

#[test]
fn a_chunk_holds_at_most_the_limit_of_remote_links() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    for i in 0..MAX_REMOTE_LINKS {
        p.link_remote(
            &a,
            LinkKind::Cites,
            &remote(b"them", &format!("t{i}")),
            None,
            Timestamp(2),
        )
        .unwrap();
    }
    assert_eq!(
        p.link_remote(
            &a,
            LinkKind::Cites,
            &remote(b"them", "one more"),
            None,
            Timestamp(3)
        ),
        Err(Error::TooLarge {
            measured: MAX_REMOTE_LINKS + 1,
            cap: MAX_REMOTE_LINKS
        })
    );
    assert_eq!(p.remote_links_from(&a).unwrap().len(), MAX_REMOTE_LINKS);
}

#[test]
fn a_stub_goes_through_the_secret_screen_and_the_refusal_is_audited_without_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = open(&dir);
    p.set_screen(Box::new(Flag));
    let a = put(&p, "mine");
    let t = remote(b"them", "x");
    for stub in [
        Stub::new("SECRET-VALUE", "ok").unwrap(),
        Stub::new("ok", "has SECRET-VALUE in it").unwrap(),
    ] {
        assert_eq!(
            p.link_remote(&a, LinkKind::Cites, &t, Some(stub), Timestamp(2)),
            Err(Error::SecretRefused {
                class: "test-class"
            })
        );
    }
    assert!(p.remote_links_from(&a).unwrap().is_empty());
    let audit = p.audit().unwrap();
    assert!(audit.iter().any(|e| e.reason() == "secret:test-class"));
    let dump = format!("{:?}{:?}", audit, p.dump_all_for_test().unwrap());
    assert!(
        !dump.contains("SECRET-VALUE"),
        "the text is nowhere in the store"
    );
}

#[test]
fn the_audit_entry_names_the_kind_and_never_the_stub_or_the_target() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    let t = remote(b"them", "x");
    p.link_remote(
        &a,
        LinkKind::Cites,
        &t,
        Some(Stub::new("Distinct Label", "Distinct snippet").unwrap()),
        Timestamp(2),
    )
    .unwrap();
    let last = p.audit().unwrap().pop().unwrap();
    assert_eq!(last.reason(), "remote Cites");
    let shown = format!("{last:?}");
    assert!(!shown.contains("Distinct") && !shown.contains(t.graph().as_str()));
}

#[test]
fn forget_removes_the_remote_links_the_stubs_and_their_reverse_entries() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    let t = remote(b"them", "x");
    p.link_remote(
        &a,
        LinkKind::Cites,
        &t,
        Some(Stub::new("Findable Label", "Findable snippet").unwrap()),
        Timestamp(2),
    )
    .unwrap();
    let findable = |p: &PersistStore| {
        p.dump_all_for_test()
            .unwrap()
            .iter()
            .any(|(_, v)| String::from_utf8_lossy(v).contains("Findable Label"))
    };
    let keys = |p: &PersistStore| -> Vec<String> {
        p.dump_all_for_test()
            .unwrap()
            .into_iter()
            .map(|(k, _)| k)
            .filter(|k| k.starts_with("x/") || k.starts_with("y/"))
            .collect()
    };
    assert!(
        findable(&p),
        "positive control: the stub text is there before"
    );
    assert_eq!(keys(&p).len(), 2);
    p.forget(&a, "someone", "reason", None, Timestamp(9))
        .unwrap();
    assert!(!findable(&p));
    assert!(keys(&p).is_empty());
    assert!(p.remote_links_to(t.graph(), t.chunk()).unwrap().is_empty());
}

#[test]
fn purge_removes_them_too() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    let t = remote(b"them", "x");
    p.link_remote(
        &a,
        LinkKind::Cites,
        &t,
        Some(Stub::new("Findable", "s").unwrap()),
        Timestamp(2),
    )
    .unwrap();
    p.forget(&a, "someone", "reason", None, Timestamp(3))
        .unwrap();
    // A second chunk with its own link survives the first chunk's removal.
    let b = put(&p, "other");
    p.link_remote(
        &b,
        LinkKind::Cites,
        &t,
        Some(Stub::new("Findable b", "s").unwrap()),
        Timestamp(4),
    )
    .unwrap();
    let who = sageant::PersonAuthority::from_person_action("typed");
    p.purge(&b, &who, Timestamp(5)).unwrap();
    assert!(
        p.dump_all_for_test()
            .unwrap()
            .iter()
            .all(|(k, _)| !k.starts_with("x/") && !k.starts_with("y/"))
    );
}

#[test]
fn removing_one_chunk_keeps_another_chunks_remote_links() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let (a, b) = (put(&p, "mine"), put(&p, "other"));
    let t = remote(b"them", "x");
    p.link_remote(&a, LinkKind::Cites, &t, None, Timestamp(2))
        .unwrap();
    p.link_remote(&b, LinkKind::Cites, &t, None, Timestamp(2))
        .unwrap();
    p.forget(&a, "someone", "reason", None, Timestamp(3))
        .unwrap();
    assert_eq!(p.remote_links_from(&b).unwrap().len(), 1);
    assert_eq!(p.remote_links_to(t.graph(), t.chunk()).unwrap().len(), 1);
}

#[test]
fn a_link_to_a_source_that_got_a_new_version_meanwhile_is_a_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    let t = remote(b"them", "x");
    let r = p.link_remote_with_hook_for_test(&a, LinkKind::Cites, &t, None, Timestamp(2), &|| {
        p.supersede(&a, "mine again", Origin::User, "cli", Timestamp(3))
            .unwrap();
    });
    assert_eq!(
        r,
        Err(Error::Conflict {
            expected: 1,
            found: 2
        })
    );
    assert!(p.remote_links_from(&a).unwrap().is_empty());
}

#[test]
fn a_newer_marker_refuses_remote_links_and_a_corrupt_record_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    let t = remote(b"them", "x");
    p.link_remote(&a, LinkKind::Cites, &t, None, Timestamp(2))
        .unwrap();
    p.put_raw_for_test(
        &format!(
            "x/{}/Cites/{}/{}",
            a.as_str(),
            t.graph(),
            t.chunk().as_str()
        ),
        b"junk".to_vec(),
    );
    assert_eq!(p.remote_links_from(&a), Err(Error::Corrupt("header")));
    p.put_raw_for_test("m/format", (VERIFIED_FORMAT + 1).to_string().into_bytes());
    assert_eq!(
        p.link_remote(&a, LinkKind::Related, &t, None, Timestamp(3)),
        Err(Error::StoreFormat {
            found: VERIFIED_FORMAT + 1,
            supported: VERIFIED_FORMAT
        })
    );
}

#[test]
fn a_reverse_entry_filed_under_the_wrong_graph_or_chunk_is_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    let t = remote(b"them", "x");
    let other_chunk = remote(b"them", "y");
    let other_graph = remote(b"someone else", "x");
    for (wrong, label) in [(&other_chunk, "chunk"), (&other_graph, "graph")] {
        let record = sageant::RemoteLink::new(
            a.clone(),
            1,
            LinkKind::Cites,
            wrong.clone(),
            None,
            Timestamp(2),
        );
        p.put_raw_for_test(
            &format!(
                "y/{}/{}/Cites/{}",
                t.graph(),
                t.chunk().as_str(),
                a.as_str()
            ),
            record.encode(),
        );
        assert_eq!(
            p.remote_links_to(t.graph(), t.chunk()),
            Err(Error::Corrupt("key does not match record")),
            "{label}"
        );
    }
}

#[test]
fn raising_a_store_to_the_newest_format_leaves_everything_already_in_it_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "first note");
    let b = put(&p, "second note");
    p.link(&a, LinkKind::Related, &b, Timestamp(2)).unwrap();
    let snap = |p: &PersistStore| {
        format!(
            "{:?}|{:?}|{:?}|{:?}|{:?}",
            p.get(&a).unwrap(),
            p.get(&b).unwrap(),
            p.history(&a).unwrap(),
            p.links_from(&a).unwrap(),
            p.list(&Default::default()).unwrap()
        )
    };
    let before = snap(&p);
    assert_eq!(p.store_format().unwrap(), Some(BASE_FORMAT));
    p.link_remote(
        &a,
        LinkKind::Cites,
        &remote(b"them", "x"),
        None,
        Timestamp(3),
    )
    .unwrap();
    assert_eq!(p.store_format().unwrap(), Some(STORE_FORMAT));
    // The new link adds a record of its own and changes nothing else; the local link list is untouched.
    assert_eq!(
        snap(&p),
        before,
        "old records read the same after the raise"
    );
    assert_eq!(p.remote_links_from(&a).unwrap().len(), 1);
    drop(p);
    let again = open(&dir);
    assert_eq!(snap(&again), before, "and after a reopen");
    assert_eq!(again.store_format().unwrap(), Some(STORE_FORMAT));
}

/// Design note section 7 on the durable store: a remote link changes no confidence, worth or local link list.
#[test]
fn a_remote_link_changes_no_confidence_worth_or_local_link_list() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "the claim");
    let b = put(&p, "a neighbour");
    p.link(&a, LinkKind::Related, &b, Timestamp(2)).unwrap();
    let now = Timestamp(1_000);
    let params = sageant::WorthParams::new(100);
    let read = |p: &PersistStore| {
        (
            p.confidence(&a).unwrap(),
            sageant::worth_of(p, &a, now, &params).unwrap().score_bp(),
            p.links_from(&a).unwrap().len(),
            p.links_to(&b).unwrap().len(),
        )
    };
    let before = read(&p);
    for (i, kind) in [
        LinkKind::Cites,
        LinkKind::Related,
        LinkKind::CorroboratedBy,
        LinkKind::ContradictedBy,
    ]
    .into_iter()
    .enumerate()
    {
        let stub = Stub::new("their title", "their snippet").unwrap();
        p.link_remote(
            &a,
            kind,
            &remote(b"other", &format!("far{i}")),
            Some(stub),
            Timestamp(3),
        )
        .unwrap();
    }
    assert_eq!(
        p.remote_links_from(&a).unwrap().len(),
        4,
        "the links are there"
    );
    assert_eq!(before, read(&p));
}
