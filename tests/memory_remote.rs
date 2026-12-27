// SPDX-License-Identifier: MIT OR Apache-2.0
//! X4 on the in-memory reference store: remote links behave as they do on PersistAnt. Written before the code.

use sageant::{
    Action, Address, ChunkId, Error, GraphId, LinkKind, MAX_REMOTE_LINKS, MemoryStore, NewChunk,
    Origin, PersonAuthority, Pin, SecretScreen, Stub, Timestamp,
};

fn put(s: &mut MemoryStore, text: &str) -> ChunkId {
    s.put(
        NewChunk::new("c", "k", text, Origin::User, "cli"),
        Timestamp(1),
    )
    .unwrap()
    .id
}

fn remote(seed: &[u8], chunk: &str) -> Address {
    let id = sageant::sha256_hex(chunk.as_bytes());
    Address::new(
        GraphId::from_seed(seed),
        ChunkId::parse(&id).unwrap(),
        Some(Pin::sha256(1, &id).unwrap()),
    )
}

struct Flag;
impl SecretScreen for Flag {
    fn screen(&self, text: &str) -> Option<&'static str> {
        text.contains("SECRET-VALUE").then_some("test-class")
    }
}

#[test]
fn a_memory_store_has_one_graph_id_and_another_store_has_another() {
    let a = MemoryStore::default();
    assert_eq!(a.graph_id(), a.graph_id(), "stable for one store");
    assert_ne!(a.graph_id(), MemoryStore::default().graph_id());
    assert_eq!(GraphId::parse(a.graph_id().as_str()).unwrap(), a.graph_id());
}

#[test]
fn a_remote_link_is_stored_read_back_and_found_from_the_target() {
    let mut s = MemoryStore::default();
    let a = put(&mut s, "mine");
    let t = remote(b"them", "theirs");
    let stub = Stub::new("Their title", "Their snippet").unwrap();
    s.link_remote(&a, LinkKind::Cites, &t, Some(stub.clone()), Timestamp(5))
        .unwrap();
    let from = s.remote_links_from(&a).unwrap();
    assert_eq!(from.len(), 1);
    assert_eq!(from[0].target(), &t);
    assert_eq!(from[0].stub(), Some(&stub));
    assert_eq!(from[0].from_version(), 1);
    let to = s.remote_links_to(t.graph(), t.chunk());
    assert_eq!(to.len(), 1);
    assert_eq!(to[0].from(), &a);
    assert!(
        s.remote_links_to(&GraphId::from_seed(b"else"), t.chunk())
            .is_empty()
    );
}

#[test]
fn refused_remote_links_change_nothing() {
    let mut s = MemoryStore::default();
    let a = put(&mut s, "mine");
    let t = remote(b"them", "x");
    let own = Address::new(s.graph_id(), t.chunk().clone(), None);
    assert_eq!(
        s.link_remote(&a, LinkKind::Cites, &own, None, Timestamp(2)),
        Err(Error::Invalid("local address"))
    );
    assert_eq!(
        s.link_remote(&a, LinkKind::PartOf, &t, None, Timestamp(2)),
        Err(Error::Invalid("remote link kind"))
    );
    let gone = ChunkId::parse(&sageant::sha256_hex(b"nope")).unwrap();
    assert_eq!(
        s.link_remote(&gone, LinkKind::Cites, &t, None, Timestamp(2)),
        Err(Error::NotFound)
    );
    assert!(s.remote_links_from(&a).unwrap().is_empty());
    assert!(s.audit().iter().all(|e| e.action() != Action::Link));
}

#[test]
fn the_same_remote_link_twice_is_a_duplicate_and_a_new_kind_is_not() {
    let mut s = MemoryStore::default();
    let a = put(&mut s, "mine");
    let t = remote(b"them", "x");
    s.link_remote(&a, LinkKind::Cites, &t, None, Timestamp(2))
        .unwrap();
    assert_eq!(
        s.link_remote(&a, LinkKind::Cites, &t, None, Timestamp(3)),
        Err(Error::DuplicateLink)
    );
    s.link_remote(&a, LinkKind::Related, &t, None, Timestamp(3))
        .unwrap();
    assert_eq!(s.remote_links_from(&a).unwrap().len(), 2);
}

#[test]
fn a_chunk_holds_at_most_the_limit_of_remote_links() {
    let mut s = MemoryStore::default();
    let a = put(&mut s, "mine");
    for n in 0..MAX_REMOTE_LINKS {
        s.link_remote(
            &a,
            LinkKind::Cites,
            &remote(b"them", &format!("c{n}")),
            None,
            Timestamp(2),
        )
        .unwrap();
    }
    assert_eq!(
        s.link_remote(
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
    assert_eq!(s.remote_links_from(&a).unwrap().len(), MAX_REMOTE_LINKS);
}

#[test]
fn a_stub_goes_through_the_secret_screen_and_the_refusal_is_audited_without_it() {
    let mut s = MemoryStore::default();
    s.set_screen(Box::new(Flag));
    let a = put(&mut s, "mine");
    let stub = Stub::new("title", "holds SECRET-VALUE here").unwrap();
    let r = s.link_remote(
        &a,
        LinkKind::Cites,
        &remote(b"them", "x"),
        Some(stub),
        Timestamp(2),
    );
    assert_eq!(
        r,
        Err(Error::SecretRefused {
            class: "test-class"
        })
    );
    assert!(s.remote_links_from(&a).unwrap().is_empty());
    let text = format!("{:?}", s.audit());
    assert!(text.contains("secret:test-class"), "{text}");
    assert!(!text.contains("SECRET-VALUE"), "{text}");
}

#[test]
fn the_audit_entry_names_the_kind_and_never_the_stub_or_the_target() {
    let mut s = MemoryStore::default();
    let a = put(&mut s, "mine");
    let t = remote(b"them", "x");
    let stub = Stub::new("Distinct label", "distinct snippet").unwrap();
    s.link_remote(&a, LinkKind::Cites, &t, Some(stub), Timestamp(2))
        .unwrap();
    let last = s.audit().last().unwrap();
    assert_eq!(last.action(), Action::Link);
    assert_eq!(last.reason(), "remote Cites");
    let text = format!("{:?}", s.audit());
    assert!(!text.contains("Distinct") && !text.contains(t.graph().as_str()));
}

#[test]
fn unlink_remote_deletes_one_link_with_its_stub_and_audits_it() {
    let mut s = MemoryStore::default();
    let a = put(&mut s, "mine");
    let (t1, t2) = (remote(b"them", "one"), remote(b"them", "two"));
    let stub = Stub::new("Gone label", "gone snippet").unwrap();
    s.link_remote(&a, LinkKind::Cites, &t1, Some(stub), Timestamp(2))
        .unwrap();
    s.link_remote(&a, LinkKind::Cites, &t2, None, Timestamp(2))
        .unwrap();
    s.unlink_remote(&a, LinkKind::Cites, &t1, Timestamp(3))
        .unwrap();
    let left = s.remote_links_from(&a).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].target(), &t2);
    assert!(s.remote_links_to(t1.graph(), t1.chunk()).is_empty());
    assert!(!s.dump_all_text().contains("Gone label"));
    let last = s.audit().last().unwrap();
    assert_eq!(
        (last.action(), last.reason()),
        (Action::Unlink, "remote Cites")
    );
    assert_eq!(
        s.unlink_remote(&a, LinkKind::Cites, &t1, Timestamp(4)),
        Err(Error::NotFound)
    );
    let own = Address::new(s.graph_id(), t1.chunk().clone(), None);
    assert_eq!(
        s.unlink_remote(&a, LinkKind::Cites, &own, Timestamp(4)),
        Err(Error::Invalid("local address"))
    );
}

#[test]
fn forget_and_purge_remove_the_remote_links_and_their_stubs_and_leave_other_chunks() {
    let mut s = MemoryStore::default();
    let (a, b) = (put(&mut s, "mine"), put(&mut s, "also mine"));
    let t = remote(b"them", "x");
    let stub = Stub::new("Forgotten label", "forgotten snippet").unwrap();
    s.link_remote(&a, LinkKind::Cites, &t, Some(stub), Timestamp(2))
        .unwrap();
    s.link_remote(&b, LinkKind::Cites, &t, None, Timestamp(2))
        .unwrap();
    s.forget(&a, "p", "r", None, Timestamp(3)).unwrap();
    assert!(!s.dump_all_text().contains("Forgotten label"));
    let to = s.remote_links_to(t.graph(), t.chunk());
    assert_eq!(to.len(), 1, "only b's link is left");
    assert_eq!(to[0].from(), &b);
    s.purge(
        &a,
        &PersonAuthority::from_person_action("typed"),
        Timestamp(4),
    )
    .unwrap();
    assert_eq!(s.remote_links_from(&b).unwrap().len(), 1);
    let c = put(&mut s, "third");
    s.link_remote(&c, LinkKind::Related, &t, None, Timestamp(5))
        .unwrap();
    s.purge(
        &c,
        &PersonAuthority::from_person_action("typed"),
        Timestamp(6),
    )
    .unwrap();
    assert_eq!(
        s.remote_links_to(t.graph(), t.chunk()).len(),
        1,
        "purging a live chunk removes its links"
    );
}

/// Design note section 7: a remote link changes no `derive_confidence`, `worth_of` or local link list. Evidence that
/// lives in another graph is a claim, not a neighbour: it must not corroborate, contradict, or add worth here.
#[test]
fn a_remote_link_changes_no_confidence_worth_or_local_link_list() {
    let mut s = MemoryStore::default();
    let a = put(&mut s, "the claim");
    let b = put(&mut s, "a neighbour");
    s.link(&a, LinkKind::Related, &b, Timestamp(2)).unwrap();
    let now = Timestamp(1_000);
    let params = sageant::WorthParams::new(100);
    let before = (
        s.confidence(&a).unwrap(),
        sageant::worth_of(&s, &a, now, &params).unwrap().score_bp(),
        s.links_from(&a).unwrap().len(),
        s.links_to(&b).unwrap().len(),
    );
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
        s.link_remote(
            &a,
            kind,
            &remote(b"other", &format!("far{i}")),
            Some(stub),
            Timestamp(3),
        )
        .unwrap();
    }
    assert_eq!(
        s.remote_links_from(&a).unwrap().len(),
        4,
        "the links are there"
    );
    let after = (
        s.confidence(&a).unwrap(),
        sageant::worth_of(&s, &a, now, &params).unwrap().score_bp(),
        s.links_from(&a).unwrap().len(),
        s.links_to(&b).unwrap().len(),
    );
    assert_eq!(before, after);
}
