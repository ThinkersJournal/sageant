// SPDX-License-Identifier: MIT OR Apache-2.0
//! X4 follow-up: `unlink_remote` deletes one link to another graph together with its stub. Written before the code.

use persistant::registry::Endpoint;
use sageant::{
    Action, Address, ChunkId, Error, GraphId, LinkKind, NewChunk, Origin, Pin, Stub, Timestamp,
};
use sageant_persistant::{PersistStore, STORE_FORMAT};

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

fn raw_has(p: &PersistStore, needle: &str) -> bool {
    p.dump_all_for_test()
        .unwrap()
        .iter()
        .any(|(k, v)| k.contains(needle) || String::from_utf8_lossy(v).contains(needle))
}

#[test]
fn unlink_removes_one_remote_link_both_ways_with_its_stub_and_leaves_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let (a, b) = (put(&p, "alpha"), put(&p, "beta"));
    let (t1, t2) = (remote(b"g1", "one"), remote(b"g2", "two"));
    let stub = Stub::new("A label", "marmoset-snippet-text").unwrap();
    p.link_remote(&a, LinkKind::Cites, &t1, Some(stub), Timestamp(2))
        .unwrap();
    p.link_remote(&a, LinkKind::Related, &t1, None, Timestamp(2))
        .unwrap();
    p.link_remote(&a, LinkKind::Cites, &t2, None, Timestamp(2))
        .unwrap();
    p.link_remote(&b, LinkKind::Cites, &t1, None, Timestamp(2))
        .unwrap();
    assert!(
        raw_has(&p, "marmoset-snippet-text"),
        "positive control: the stub is stored"
    );
    p.unlink_remote(&a, LinkKind::Cites, &t1, Timestamp(5))
        .unwrap();
    assert!(
        !raw_has(&p, "marmoset-snippet-text"),
        "the stub text is gone from the store"
    );
    // Forward side: a keeps (Related, t1) and (Cites, t2), b keeps its own.
    let kinds: Vec<_> = p
        .remote_links_from(&a)
        .unwrap()
        .iter()
        .map(|l| (l.kind(), l.target().clone()))
        .collect();
    assert_eq!(kinds.len(), 2);
    assert!(
        kinds.contains(&(LinkKind::Related, t1.clone()))
            && kinds.contains(&(LinkKind::Cites, t2.clone()))
    );
    assert_eq!(p.remote_links_from(&b).unwrap().len(), 1);
    // Reverse side agrees: t1 is pointed at by a (Related) and b (Cites) only.
    let back: Vec<_> = p
        .remote_links_to(t1.graph(), t1.chunk())
        .unwrap()
        .iter()
        .map(|l| (l.kind(), l.from().clone()))
        .collect();
    assert_eq!(back.len(), 2);
    assert!(
        back.contains(&(LinkKind::Related, a.clone()))
            && back.contains(&(LinkKind::Cites, b.clone()))
    );
    // Gone means gone: a second unlink and an unknown link are NotFound, and the chunk is untouched.
    assert_eq!(
        p.unlink_remote(&a, LinkKind::Cites, &t1, Timestamp(6)),
        Err(Error::NotFound)
    );
    assert_eq!(p.get(&a).unwrap().version(), 1);
    assert_eq!(
        p.store_format().unwrap(),
        Some(STORE_FORMAT),
        "the marker never goes back down"
    );
}

#[test]
fn unlink_is_audited_with_the_kind_and_never_the_stub() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "alpha");
    let t = remote(b"g1", "one");
    p.link_remote(
        &a,
        LinkKind::Cites,
        &t,
        Some(Stub::new("L", "marmoset-snippet-text").unwrap()),
        Timestamp(2),
    )
    .unwrap();
    assert_eq!(
        p.unlink_remote(&a, LinkKind::Related, &t, Timestamp(4)),
        Err(Error::NotFound)
    );
    p.unlink_remote(&a, LinkKind::Cites, &t, Timestamp(5))
        .unwrap();
    let log = p.audit().unwrap();
    let unlinks: Vec<_> = log
        .iter()
        .filter(|e| e.action() == Action::Unlink)
        .collect();
    assert_eq!(unlinks.len(), 1, "a refusal audits nothing");
    assert_eq!(unlinks[0].reason(), "remote Cites");
    assert_eq!(unlinks[0].id(), Some(&a));
    assert!(!format!("{log:?}").contains("marmoset"));
}

#[test]
fn unlink_refuses_a_forgotten_source_and_a_local_address() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "alpha");
    let t = remote(b"g1", "one");
    p.link_remote(&a, LinkKind::Cites, &t, None, Timestamp(2))
        .unwrap();
    let local = Address::new(p.graph_id().unwrap(), a.clone(), None);
    assert_eq!(
        p.unlink_remote(&a, LinkKind::Cites, &local, Timestamp(3)),
        Err(Error::Invalid("local address"))
    );
    p.forget(&a, "me", "r", None, Timestamp(4)).unwrap();
    assert_eq!(
        p.unlink_remote(&a, LinkKind::Cites, &t, Timestamp(5)),
        Err(Error::Forgotten)
    );
}
