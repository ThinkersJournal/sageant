// SPDX-License-Identifier: MIT OR Apache-2.0
//! X4 stub verification on the in-memory store (docs/DESIGN-CROSS-GRAPH-LINKS.md section 3): a host that fetched the
//! target's content asks the store to check it against the pin and the stub. Written before the code.

use sageant::{
    Action, Address, ChunkId, Error, GraphId, LinkKind, MemoryStore, NewChunk, Origin, Pin, Stub,
    Timestamp, Verified, sha256_hex,
};

const THEIRS: &str = "Owls hunt at night and sleep by day.";

fn put(s: &mut MemoryStore, text: &str) -> ChunkId {
    s.put(
        NewChunk::new("c", "k", text, Origin::User, "cli"),
        Timestamp(1),
    )
    .unwrap()
    .id
}

/// A pinned address of `content` in another graph.
fn pinned(content: &str) -> Address {
    let hash = sha256_hex(content.as_bytes());
    Address::new(
        GraphId::from_seed(b"them"),
        ChunkId::parse(&hash).unwrap(),
        Some(Pin::sha256(1, &hash).unwrap()),
    )
}

fn linked(s: &mut MemoryStore, target: &Address, snippet: &str) -> ChunkId {
    let a = put(s, "mine");
    let stub = Stub::new("Owls", snippet).unwrap();
    s.link_remote(&a, LinkKind::Cites, target, Some(stub), Timestamp(2))
        .unwrap();
    a
}

#[test]
fn a_new_remote_link_is_not_verified() {
    let mut s = MemoryStore::default();
    let t = pinned(THEIRS);
    let a = linked(&mut s, &t, "hunt at night");
    assert_eq!(s.remote_links_from(&a).unwrap()[0].verified(), Verified::No);
}

#[test]
fn content_that_hashes_to_the_pin_and_holds_the_snippet_verifies() {
    let mut s = MemoryStore::default();
    let t = pinned(THEIRS);
    let a = linked(&mut s, &t, "hunt at night");
    let v = s
        .verify_remote_link(&a, LinkKind::Cites, &t, THEIRS, Timestamp(3))
        .unwrap();
    assert_eq!(v, Verified::Yes);
    assert_eq!(
        s.remote_links_from(&a).unwrap()[0].verified(),
        Verified::Yes
    );
    assert_eq!(
        s.remote_links_to(t.graph(), t.chunk())[0].verified(),
        Verified::Yes
    );
    let last = s.audit().last().unwrap();
    assert_eq!(
        (last.action(), last.reason()),
        (Action::Note, "remote verify Cites: yes")
    );
    assert!(!format!("{:?}", s.audit()).contains("hunt at night"));
}

#[test]
fn a_stub_with_no_snippet_verifies_on_the_hash_alone() {
    let mut s = MemoryStore::default();
    let t = pinned(THEIRS);
    let a = linked(&mut s, &t, "");
    let v = s
        .verify_remote_link(&a, LinkKind::Cites, &t, THEIRS, Timestamp(3))
        .unwrap();
    assert_eq!(v, Verified::Yes);
}

#[test]
fn content_that_does_not_hash_to_the_pin_fails_and_keeps_the_stub() {
    let mut s = MemoryStore::default();
    let t = pinned(THEIRS);
    let a = linked(&mut s, &t, "hunt at night");
    let v = s
        .verify_remote_link(
            &a,
            LinkKind::Cites,
            &t,
            "Owls hunt at night and sleep by day!",
            Timestamp(3),
        )
        .unwrap();
    assert_eq!(v, Verified::Failed);
    let link = &s.remote_links_from(&a).unwrap()[0];
    assert_eq!(link.verified(), Verified::Failed);
    assert_eq!(
        link.stub().unwrap().snippet(),
        "hunt at night",
        "kept, not replaced"
    );
}

#[test]
fn a_snippet_that_is_not_in_the_content_is_not_verified() {
    let mut s = MemoryStore::default();
    let t = pinned(THEIRS);
    let a = linked(&mut s, &t, "owls fly by day");
    let v = s
        .verify_remote_link(&a, LinkKind::Cites, &t, THEIRS, Timestamp(3))
        .unwrap();
    assert_eq!(v, Verified::Failed);
}

#[test]
fn a_later_check_replaces_the_earlier_mark() {
    let mut s = MemoryStore::default();
    let t = pinned(THEIRS);
    let a = linked(&mut s, &t, "hunt at night");
    let wrong = "something else entirely";
    assert_eq!(
        s.verify_remote_link(&a, LinkKind::Cites, &t, wrong, Timestamp(3)),
        Ok(Verified::Failed)
    );
    assert_eq!(
        s.verify_remote_link(&a, LinkKind::Cites, &t, THEIRS, Timestamp(4)),
        Ok(Verified::Yes)
    );
    assert_eq!(
        s.remote_links_from(&a).unwrap()[0].verified(),
        Verified::Yes
    );
}

#[test]
fn a_floating_link_is_never_verified() {
    let mut s = MemoryStore::default();
    let hash = sha256_hex(THEIRS.as_bytes());
    let floating = Address::new(
        GraphId::from_seed(b"them"),
        ChunkId::parse(&hash).unwrap(),
        None,
    );
    let a = linked(&mut s, &floating, "hunt at night");
    assert_eq!(
        s.verify_remote_link(&a, LinkKind::Cites, &floating, THEIRS, Timestamp(3)),
        Err(Error::Invalid("unpinned link"))
    );
    assert_eq!(s.remote_links_from(&a).unwrap()[0].verified(), Verified::No);
}

#[test]
fn a_pin_by_another_algorithm_is_never_verified() {
    let mut s = MemoryStore::default();
    let hash = sha256_hex(THEIRS.as_bytes());
    let other = Address::new(
        GraphId::from_seed(b"them"),
        ChunkId::parse(&hash).unwrap(),
        Some(Pin::new(1, "blake3", "abcdef").unwrap()),
    );
    let a = linked(&mut s, &other, "hunt at night");
    assert_eq!(
        s.verify_remote_link(&a, LinkKind::Cites, &other, THEIRS, Timestamp(3)),
        Err(Error::Invalid("hash algorithm"))
    );
    assert_eq!(s.remote_links_from(&a).unwrap()[0].verified(), Verified::No);
}

#[test]
fn an_unknown_link_a_local_target_or_a_forgotten_source_is_refused() {
    let mut s = MemoryStore::default();
    let t = pinned(THEIRS);
    let a = linked(&mut s, &t, "hunt at night");
    let other = pinned("another text");
    assert_eq!(
        s.verify_remote_link(&a, LinkKind::Cites, &other, "another text", Timestamp(3)),
        Err(Error::NotFound)
    );
    assert_eq!(
        s.verify_remote_link(&a, LinkKind::Related, &t, THEIRS, Timestamp(3)),
        Err(Error::NotFound)
    );
    let own = Address::new(s.graph_id(), t.chunk().clone(), t.pin().cloned());
    assert_eq!(
        s.verify_remote_link(&a, LinkKind::Cites, &own, THEIRS, Timestamp(3)),
        Err(Error::Invalid("local address"))
    );
    s.forget(&a, "me", "gone", None, Timestamp(4)).unwrap();
    assert_eq!(
        s.verify_remote_link(&a, LinkKind::Cites, &t, THEIRS, Timestamp(5)),
        Err(Error::Forgotten)
    );
}

#[test]
fn a_refused_check_audits_nothing_and_changes_nothing() {
    let mut s = MemoryStore::default();
    let t = pinned(THEIRS);
    let a = linked(&mut s, &t, "hunt at night");
    let before = s.audit().len();
    assert_eq!(
        s.verify_remote_link(&a, LinkKind::PartOf, &t, THEIRS, Timestamp(3)),
        Err(Error::Invalid("remote link kind"))
    );
    assert_eq!(s.audit().len(), before);
    assert_eq!(s.remote_links_from(&a).unwrap()[0].verified(), Verified::No);
}

#[test]
fn the_mark_names_round_trip_and_unknown_names_are_refused() {
    for v in [Verified::No, Verified::Yes, Verified::Failed] {
        assert_eq!(Verified::parse(v.name()), Ok(v));
    }
    assert_eq!(Verified::parse("maybe"), Err(Error::Invalid("verified")));
}

/// A marked record is stored under the second header and its mark is `yes` or `failed`; the first header carries none.
/// Found by a mutation run: nothing had yet tried a second-header record whose mark is `no`.
#[test]
fn a_second_header_record_must_carry_yes_or_failed() {
    use sageant::RemoteLink;
    let t = pinned(THEIRS);
    let link = RemoteLink::new(
        ChunkId::parse(&"01".repeat(32)).unwrap(),
        1,
        LinkKind::Cites,
        t,
        None,
        Timestamp(1),
    );
    let marked = link.checked_against(THEIRS).unwrap();
    assert_eq!(marked.verified(), Verified::Yes);
    let good = String::from_utf8(marked.encode()).unwrap();
    assert!(good.starts_with("sageant-remote-link/2\n"));
    assert_eq!(RemoteLink::decode(good.as_bytes()), Ok(marked));
    for (old, new, why) in [
        ("verified 3\nyes\n", "verified 2\nno\n", "no"),
        ("verified 3\nyes\n", "verified 5\nmaybe\n", "unknown"),
        (
            "verified 3\nyes\n",
            "verified 6\nfailed\n",
            "failed is allowed",
        ),
    ] {
        assert_eq!(good.matches(old).count(), 1, "{why}: anchor");
        let bad = good.replace(old, new);
        let got = RemoteLink::decode(bad.as_bytes());
        if why == "failed is allowed" {
            assert_eq!(got.unwrap().verified(), Verified::Failed);
        } else {
            assert_eq!(got, Err(Error::Corrupt("verified")), "{why}");
        }
    }
    // A first-header record may not carry a mark at all.
    let first = RemoteLink::new(
        ChunkId::parse(&"01".repeat(32)).unwrap(),
        1,
        LinkKind::Cites,
        pinned(THEIRS),
        None,
        Timestamp(1),
    );
    let plain = String::from_utf8(first.encode()).unwrap();
    let with_mark = format!("{plain}verified 3\nyes\n");
    assert!(RemoteLink::decode(with_mark.as_bytes()).is_err());
}
