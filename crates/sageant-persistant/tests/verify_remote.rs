// SPDX-License-Identifier: MIT OR Apache-2.0
//! X4 stub verification on PersistAnt (docs/DESIGN-CROSS-GRAPH-LINKS.md section 3): the mark is stored under a second
//! record header, raises the store-format marker one way, and never appears until a check is made. Written before
//! the code.

use persistant::registry::Endpoint;
use sageant::{
    Address, ChunkId, Error, GraphId, LinkKind, NewChunk, Origin, Pin, Stub, Timestamp, Verified,
    sha256_hex,
};
use sageant_persistant::{PersistStore, STORE_FORMAT, VERIFIED_FORMAT};

const THEIRS: &str = "Owls hunt at night and sleep by day.";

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

fn pinned(content: &str) -> Address {
    let hash = sha256_hex(content.as_bytes());
    Address::new(
        GraphId::from_seed(b"them"),
        ChunkId::parse(&hash).unwrap(),
        Some(Pin::sha256(1, &hash).unwrap()),
    )
}

fn linked(p: &PersistStore, target: &Address, snippet: &str) -> ChunkId {
    let a = put(p, &format!("mine, citing {snippet}"));
    let stub = Stub::new("Owls", snippet).unwrap();
    p.link_remote(&a, LinkKind::Cites, target, Some(stub), Timestamp(2))
        .unwrap();
    a
}

/// The stored remote-link records: (key, first line of the value).
fn remote_records(p: &PersistStore) -> Vec<(String, String)> {
    p.dump_all_for_test()
        .unwrap()
        .into_iter()
        .filter(|(k, _)| k.starts_with("x/") || k.starts_with("y/"))
        .map(|(k, v)| {
            let text = String::from_utf8_lossy(&v).into_owned();
            (k, text.lines().next().unwrap_or("").to_owned())
        })
        .collect()
}

#[test]
fn an_unchecked_link_keeps_the_first_header_and_the_store_stays_at_format_two() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let t = pinned(THEIRS);
    let a = linked(&p, &t, "hunt at night");
    assert_eq!(p.remote_links_from(&a).unwrap()[0].verified(), Verified::No);
    assert_eq!(p.store_format().unwrap(), Some(STORE_FORMAT));
    let records = remote_records(&p);
    assert_eq!(records.len(), 2, "forward and reverse");
    assert!(
        records
            .iter()
            .all(|(_, head)| head == "sageant-remote-link/1"),
        "{records:?}"
    );
}

#[test]
fn a_matching_check_marks_the_link_under_the_second_header_and_raises_the_marker() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let t = pinned(THEIRS);
    let a = linked(&p, &t, "hunt at night");
    let v = p
        .verify_remote_link(&a, LinkKind::Cites, &t, THEIRS, Timestamp(3))
        .unwrap();
    assert_eq!(v, Verified::Yes);
    assert_eq!(
        p.remote_links_from(&a).unwrap()[0].verified(),
        Verified::Yes
    );
    assert_eq!(
        p.remote_links_to(t.graph(), t.chunk()).unwrap()[0].verified(),
        Verified::Yes
    );
    assert_eq!(p.store_format().unwrap(), Some(VERIFIED_FORMAT));
    let records = remote_records(&p);
    assert_eq!(records.len(), 2);
    assert!(
        records
            .iter()
            .all(|(_, head)| head == "sageant-remote-link/2"),
        "{records:?}"
    );
    // It survives a reopen.
    drop(p);
    assert_eq!(
        open(&dir).remote_links_from(&a).unwrap()[0].verified(),
        Verified::Yes
    );
}

#[test]
fn a_failed_check_is_marked_too_and_keeps_the_stub() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let t = pinned(THEIRS);
    let a = linked(&p, &t, "hunt at night");
    let v = p
        .verify_remote_link(&a, LinkKind::Cites, &t, "not what was pinned", Timestamp(3))
        .unwrap();
    assert_eq!(v, Verified::Failed);
    let link = &p.remote_links_from(&a).unwrap()[0];
    assert_eq!(link.verified(), Verified::Failed);
    assert_eq!(link.stub().unwrap().snippet(), "hunt at night");
    assert_eq!(p.store_format().unwrap(), Some(VERIFIED_FORMAT));
}

#[test]
fn a_snippet_not_in_the_content_fails_and_a_later_check_can_replace_the_mark() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let t = pinned(THEIRS);
    let a = linked(&p, &t, "owls fly by day");
    assert_eq!(
        p.verify_remote_link(&a, LinkKind::Cites, &t, THEIRS, Timestamp(3)),
        Ok(Verified::Failed)
    );
    let b = linked(&p, &t, "hunt at night");
    assert_eq!(
        p.verify_remote_link(&b, LinkKind::Cites, &t, THEIRS, Timestamp(4)),
        Ok(Verified::Yes)
    );
    assert_eq!(
        p.verify_remote_link(&b, LinkKind::Cites, &t, "changed", Timestamp(5)),
        Ok(Verified::Failed)
    );
    assert_eq!(
        p.remote_links_from(&b).unwrap()[0].verified(),
        Verified::Failed
    );
}

#[test]
fn a_refused_check_changes_nothing_not_even_the_marker() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let hash = sha256_hex(THEIRS.as_bytes());
    let floating = Address::new(
        GraphId::from_seed(b"them"),
        ChunkId::parse(&hash).unwrap(),
        None,
    );
    let a = linked(&p, &floating, "hunt at night");
    let audits = p.audit().unwrap().len();
    assert_eq!(
        p.verify_remote_link(&a, LinkKind::Cites, &floating, THEIRS, Timestamp(3)),
        Err(Error::Invalid("unpinned link"))
    );
    let unknown = pinned("another text");
    assert_eq!(
        p.verify_remote_link(&a, LinkKind::Cites, &unknown, "another text", Timestamp(3)),
        Err(Error::NotFound)
    );
    let own = Address::new(p.graph_id().unwrap(), floating.chunk().clone(), None);
    assert_eq!(
        p.verify_remote_link(&a, LinkKind::Cites, &own, THEIRS, Timestamp(3)),
        Err(Error::Invalid("local address"))
    );
    assert_eq!(p.store_format().unwrap(), Some(STORE_FORMAT));
    assert_eq!(p.audit().unwrap().len(), audits);
    assert_eq!(p.remote_links_from(&a).unwrap()[0].verified(), Verified::No);
}

#[test]
fn a_pin_by_another_algorithm_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let hash = sha256_hex(THEIRS.as_bytes());
    let other = Address::new(
        GraphId::from_seed(b"them"),
        ChunkId::parse(&hash).unwrap(),
        Some(Pin::new(1, "blake3", "abcdef").unwrap()),
    );
    let a = linked(&p, &other, "hunt at night");
    assert_eq!(
        p.verify_remote_link(&a, LinkKind::Cites, &other, THEIRS, Timestamp(3)),
        Err(Error::Invalid("hash algorithm"))
    );
    assert_eq!(p.store_format().unwrap(), Some(STORE_FORMAT));
}

#[test]
fn the_check_is_audited_as_a_note_without_the_stub_or_the_content() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let t = pinned(THEIRS);
    let a = linked(&p, &t, "hunt at night");
    p.verify_remote_link(&a, LinkKind::Cites, &t, THEIRS, Timestamp(3))
        .unwrap();
    let log = p.audit().unwrap();
    let last = log.last().unwrap();
    assert_eq!(last.reason(), "remote verify Cites: yes");
    let text = format!("{log:?}");
    assert!(
        !text.contains("hunt at night") && !text.contains("sleep by day"),
        "{text}"
    );
}

#[test]
fn forgetting_the_source_removes_a_marked_link_from_both_keys() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let t = pinned(THEIRS);
    let a = linked(&p, &t, "hunt at night");
    p.verify_remote_link(&a, LinkKind::Cites, &t, THEIRS, Timestamp(3))
        .unwrap();
    p.forget(&a, "me", "gone", None, Timestamp(4)).unwrap();
    assert!(remote_records(&p).is_empty());
}

#[test]
fn a_later_write_that_needs_an_older_marker_never_lowers_the_marker() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let t = pinned(THEIRS);
    let a = linked(&p, &t, "hunt at night");
    p.verify_remote_link(&a, LinkKind::Cites, &t, THEIRS, Timestamp(3))
        .unwrap();
    assert_eq!(p.store_format().unwrap(), Some(VERIFIED_FORMAT));
    // A share and a second remote link each ask for format 2 (STORE_FORMAT), which is below the 3 the store has.
    p.put(
        NewChunk::new(
            "other",
            "k",
            "something in another collection",
            Origin::User,
            "cli",
        ),
        Timestamp(4),
    )
    .unwrap();
    p.share("other", &a, None, Timestamp(5)).unwrap();
    linked(&p, &pinned("A second thing they hold."), "second");
    assert!(STORE_FORMAT < VERIFIED_FORMAT);
    assert_eq!(p.store_format().unwrap(), Some(VERIFIED_FORMAT));
}
