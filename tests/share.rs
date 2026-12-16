// SPDX-License-Identifier: MIT OR Apache-2.0
//! X5 sharing by reference (docs/DESIGN-SHARING.md): a share puts a chunk lineage into another collection's membership
//! without copying it. **Sharing is membership, not visibility**: reads stay open. Written before the code.

use sageant::{Action, ChunkId, Error, MemoryStore, NewChunk, Origin, Timestamp};

fn put_in(s: &mut MemoryStore, collection: &str, text: &str) -> ChunkId {
    s.put(
        NewChunk::new(collection, "k", text, Origin::User, "cli"),
        Timestamp(1),
    )
    .unwrap()
    .id
}

fn store() -> (MemoryStore, ChunkId, ChunkId) {
    let mut s = MemoryStore::new();
    let mine = put_in(&mut s, "notes", "my note");
    let theirs = put_in(&mut s, "team", "team note");
    (s, mine, theirs)
}

#[test]
fn a_share_makes_a_chunk_a_member_of_another_collection_and_changes_nothing_else() {
    let (mut s, mine, _) = store();
    let before = s.get(&mine).unwrap().clone();
    s.share("team", &mine, None, Timestamp(5)).unwrap();
    let in_team = s.shares_in("team");
    assert_eq!(in_team.len(), 1);
    assert_eq!(
        (
            in_team[0].collection(),
            in_team[0].chunk(),
            in_team[0].pin()
        ),
        ("team", &mine, None)
    );
    assert_eq!(s.shares_of(&mine).unwrap().len(), 1);
    assert!(s.shares_in("notes").is_empty());
    assert_eq!(
        s.get(&mine).unwrap().encode(),
        before.encode(),
        "the chunk is the same object, byte for byte"
    );
    assert_eq!(s.get(&mine).unwrap().collection(), "notes");
}

#[test]
fn a_share_is_refused_for_the_wrong_things_and_a_refusal_changes_nothing() {
    let (mut s, mine, _) = store();
    let nobody = ChunkId::parse(&sageant::sha256_hex(b"nobody")).unwrap();
    let audit_before = s.audit().len();
    // No new collections on share.
    assert_eq!(
        s.share("nowhere", &mine, None, Timestamp(5)),
        Err(Error::NotFound)
    );
    // Unknown chunk.
    assert_eq!(
        s.share("team", &nobody, None, Timestamp(5)),
        Err(Error::NotFound)
    );
    // Into its own home collection.
    assert_eq!(
        s.share("notes", &mine, None, Timestamp(5)),
        Err(Error::Invalid("share home"))
    );
    // A pin that is not a version of the chunk.
    assert_eq!(
        s.share("team", &mine, Some(0), Timestamp(5)),
        Err(Error::Invalid("share pin"))
    );
    assert_eq!(
        s.share("team", &mine, Some(2), Timestamp(5)),
        Err(Error::Invalid("share pin"))
    );
    assert!(s.shares_in("team").is_empty());
    assert_eq!(s.audit().len(), audit_before);
    // The same share twice is a duplicate.
    s.share("team", &mine, Some(1), Timestamp(5)).unwrap();
    assert_eq!(
        s.share("team", &mine, None, Timestamp(6)),
        Err(Error::DuplicateLink)
    );
}

#[test]
fn a_pinned_share_keeps_its_version_and_a_floating_one_follows_the_head() {
    let (mut s, mine, _) = store();
    let other = put_in(&mut s, "notes", "other note");
    s.share("team", &mine, Some(1), Timestamp(5)).unwrap();
    s.share("team", &other, None, Timestamp(5)).unwrap();
    s.supersede(&mine, "my note, revised", Origin::User, "cli", Timestamp(6))
        .unwrap();
    s.supersede(
        &other,
        "other note, revised",
        Origin::User,
        "cli",
        Timestamp(6),
    )
    .unwrap();
    let mut shown = s.shares_in("team");
    shown.sort_by_key(|x| x.pin().is_none());
    assert_eq!(shown[0].pin(), Some(1));
    assert_eq!(
        shown[0].shown_version(2),
        1,
        "pinned: version 1 whatever the head is"
    );
    assert_eq!(shown[1].shown_version(2), 2, "floating: the head");
}

#[test]
fn unshare_removes_one_membership_and_leaves_the_chunk_and_its_other_shares() {
    let (mut s, mine, _) = store();
    put_in(&mut s, "other", "x");
    s.share("team", &mine, None, Timestamp(5)).unwrap();
    s.share("other", &mine, None, Timestamp(5)).unwrap();
    s.unshare("team", &mine, Timestamp(6)).unwrap();
    assert!(s.shares_in("team").is_empty());
    assert_eq!(s.shares_in("other").len(), 1);
    assert!(s.get(&mine).is_ok());
    assert_eq!(s.unshare("team", &mine, Timestamp(7)), Err(Error::NotFound));
}

#[test]
fn sharing_and_unsharing_are_audited_with_the_collection_and_never_content() {
    let (mut s, mine, _) = store();
    s.share("team", &mine, None, Timestamp(5)).unwrap();
    s.unshare("team", &mine, Timestamp(6)).unwrap();
    let log = s.audit();
    let tail = &log[log.len() - 2..];
    assert_eq!(
        (tail[0].action(), tail[0].reason()),
        (Action::Share, "team")
    );
    assert_eq!(
        (tail[1].action(), tail[1].reason()),
        (Action::Unshare, "team")
    );
    assert_eq!(tail[0].id(), Some(&mine));
    assert!(!format!("{log:?}").contains("my note"));
    assert_eq!(Action::parse(Action::Share.name()), Ok(Action::Share));
    assert_eq!(Action::parse(Action::Unshare.name()), Ok(Action::Unshare));
}

#[test]
fn forget_and_purge_remove_a_chunks_memberships_and_another_chunks_stay() {
    let (mut s, mine, theirs) = store();
    let keep = put_in(&mut s, "notes", "keep me");
    s.share("team", &mine, None, Timestamp(5)).unwrap();
    s.share("team", &keep, None, Timestamp(5)).unwrap();
    s.forget(&mine, "me", "reason", None, Timestamp(9)).unwrap();
    let left = s.shares_in("team");
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].chunk(), &keep);
    assert!(matches!(s.shares_of(&mine), Err(Error::Forgotten)));
    // Forgetting the only chunk homed in a collection does not leave a share dangling: memberships of a removed chunk
    // never list. (`theirs` is untouched.)
    assert!(s.get(&theirs).is_ok());
    s.forget(&keep, "me", "reason", None, Timestamp(9)).unwrap();
    assert!(s.shares_in("team").is_empty());
}

#[test]
fn purge_removes_memberships_too() {
    let (mut s, mine, _) = store();
    s.share("team", &mine, None, Timestamp(5)).unwrap();
    let who = sageant::PersonAuthority::from_person_action("typed");
    s.purge(&mine, &who, Timestamp(9)).unwrap();
    assert!(s.shares_in("team").is_empty());
}
