// SPDX-License-Identifier: MIT OR Apache-2.0
//! X5 shares in the persistent store: `s/` and `z/` records, the format marker, and what forget and purge remove.
//! Sharing is membership, not visibility. Written before the code.

use persistant::registry::Endpoint;
use sageant::{Action, ChunkId, Error, NewChunk, Origin, Timestamp};
use sageant_persistant::{BASE_FORMAT, PersistStore, STORE_FORMAT, VERIFIED_FORMAT};

fn open(dir: &tempfile::TempDir) -> PersistStore {
    PersistStore::open("sqlite", &Endpoint::Path(dir.path().join("s.db"))).unwrap()
}

fn put_in(p: &PersistStore, collection: &str, text: &str) -> ChunkId {
    p.put(
        NewChunk::new(collection, "k", text, Origin::User, "cli"),
        Timestamp(1),
    )
    .unwrap()
    .id
}

fn keys(p: &PersistStore, prefix: &str) -> Vec<String> {
    p.dump_all_for_test()
        .unwrap()
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| k.starts_with(prefix))
        .collect()
}

fn setup() -> (tempfile::TempDir, PersistStore, ChunkId) {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let mine = put_in(&p, "notes", "my note");
    put_in(&p, "team", "team note");
    (dir, p, mine)
}

#[test]
fn a_share_is_stored_read_back_from_both_sides_and_survives_a_reopen() {
    let (dir, p, mine) = setup();
    p.share("team", &mine, Some(1), Timestamp(5)).unwrap();
    let in_team = p.shares_in("team").unwrap();
    assert_eq!(in_team.len(), 1);
    assert_eq!(
        (
            in_team[0].collection(),
            in_team[0].chunk(),
            in_team[0].pin(),
            in_team[0].at()
        ),
        ("team", &mine, Some(1), Timestamp(5))
    );
    assert_eq!(p.shares_of(&mine).unwrap(), in_team);
    assert!(p.shares_in("notes").unwrap().is_empty());
    assert_eq!(keys(&p, "s/").len(), 1);
    assert_eq!(keys(&p, "z/").len(), 1);
    drop(p);
    assert_eq!(open(&dir).shares_in("team").unwrap(), in_team);
}

#[test]
fn the_marker_rises_only_on_the_first_share_and_a_refusal_changes_nothing() {
    let (_dir, p, mine) = setup();
    assert_eq!(p.store_format().unwrap(), Some(BASE_FORMAT));
    let nobody = ChunkId::parse(&sageant::sha256_hex(b"nobody")).unwrap();
    assert_eq!(
        p.share("nowhere", &mine, None, Timestamp(5)),
        Err(Error::NotFound)
    );
    assert_eq!(
        p.share("team", &nobody, None, Timestamp(5)),
        Err(Error::NotFound)
    );
    assert_eq!(
        p.share("notes", &mine, None, Timestamp(5)),
        Err(Error::Invalid("share home"))
    );
    assert_eq!(
        p.share("team", &mine, Some(0), Timestamp(5)),
        Err(Error::Invalid("share pin"))
    );
    assert_eq!(
        p.share("team", &mine, Some(2), Timestamp(5)),
        Err(Error::Invalid("share pin"))
    );
    assert_eq!(
        p.store_format().unwrap(),
        Some(BASE_FORMAT),
        "refusals leave the marker alone"
    );
    assert!(keys(&p, "s/").is_empty() && keys(&p, "z/").is_empty());
    p.share("team", &mine, None, Timestamp(5)).unwrap();
    assert_eq!(p.store_format().unwrap(), Some(STORE_FORMAT));
    assert_eq!(
        p.share("team", &mine, Some(1), Timestamp(6)),
        Err(Error::DuplicateLink)
    );
}

#[test]
fn a_collection_name_that_holds_a_slash_does_not_leak_into_another_collections_shares() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put_in(&p, "notes", "a");
    put_in(&p, "team", "t");
    put_in(&p, "team/sub", "s");
    p.share("team", &a, None, Timestamp(5)).unwrap();
    assert_eq!(p.shares_in("team").unwrap().len(), 1);
    assert!(
        p.shares_in("team/sub").unwrap().is_empty(),
        "prefix of another name is not membership"
    );
    p.share("team/sub", &a, None, Timestamp(6)).unwrap();
    assert_eq!(p.shares_in("team").unwrap().len(), 1);
    assert_eq!(p.shares_in("team/sub").unwrap().len(), 1);
    assert_eq!(p.shares_of(&a).unwrap().len(), 2);
}

#[test]
fn unshare_removes_one_membership_and_is_audited_with_the_collection_never_content() {
    let (_dir, p, mine) = setup();
    put_in(&p, "other", "x");
    p.share("team", &mine, None, Timestamp(5)).unwrap();
    p.share("other", &mine, None, Timestamp(5)).unwrap();
    p.unshare("team", &mine, Timestamp(6)).unwrap();
    assert!(p.shares_in("team").unwrap().is_empty());
    assert_eq!(p.shares_in("other").unwrap().len(), 1);
    assert_eq!(keys(&p, "s/").len(), 1);
    assert_eq!(keys(&p, "z/").len(), 1);
    assert_eq!(p.unshare("team", &mine, Timestamp(7)), Err(Error::NotFound));
    let log = p.audit().unwrap();
    let shares: Vec<_> = log
        .iter()
        .filter(|e| matches!(e.action(), Action::Share | Action::Unshare))
        .map(|e| (e.action(), e.reason().to_owned()))
        .collect();
    assert_eq!(
        shares,
        vec![
            (Action::Share, "team".to_owned()),
            (Action::Share, "other".to_owned()),
            (Action::Unshare, "team".to_owned())
        ]
    );
    assert!(!format!("{log:?}").contains("my note"));
}

#[test]
fn forget_and_purge_remove_a_chunks_memberships_from_both_keys_and_keep_another_chunks() {
    let (_dir, p, mine) = setup();
    let keep = put_in(&p, "notes", "keep me");
    p.share("team", &mine, None, Timestamp(5)).unwrap();
    p.share("team", &keep, None, Timestamp(5)).unwrap();
    assert_eq!(
        (keys(&p, "s/").len(), keys(&p, "z/").len()),
        (2, 2),
        "positive control"
    );
    p.forget(&mine, "me", "reason", None, Timestamp(9)).unwrap();
    assert_eq!((keys(&p, "s/").len(), keys(&p, "z/").len()), (1, 1));
    assert_eq!(p.shares_in("team").unwrap().len(), 1);
    assert_eq!(p.shares_of(&mine), Err(Error::Forgotten));
    let who = sageant::PersonAuthority::from_person_action("typed");
    p.purge(&keep, &who, Timestamp(10)).unwrap();
    assert!(keys(&p, "s/").is_empty() && keys(&p, "z/").is_empty());
}

#[test]
fn a_share_recorded_while_the_chunk_is_superseded_or_forgotten_is_not_left_dangling() {
    let (_dir, p, mine) = setup();
    let r = p.share_with_hook_for_test("team", &mine, Some(1), Timestamp(5), &|| {
        p.forget(&mine, "me", "reason", None, Timestamp(9)).unwrap();
    });
    assert!(
        matches!(r, Err(Error::Forgotten | Error::Conflict { .. })),
        "{r:?}"
    );
    assert!(keys(&p, "s/").is_empty() && keys(&p, "z/").is_empty());
}

#[test]
fn a_newer_marker_refuses_shares_and_corrupt_or_misfiled_records_are_named() {
    let (_dir, p, mine) = setup();
    p.share("team", &mine, None, Timestamp(5)).unwrap();
    let s_key = keys(&p, "s/").remove(0);
    p.put_raw_for_test(&s_key, b"junk".to_vec());
    assert_eq!(p.shares_in("team"), Err(Error::Corrupt("header")));
    // A record filed under another collection's key is named.
    p.unshare("team", &mine, Timestamp(6)).ok();
    p.put_raw_for_test("m/format", (VERIFIED_FORMAT + 1).to_string().into_bytes());
    assert_eq!(
        p.share("team", &mine, None, Timestamp(7)),
        Err(Error::StoreFormat {
            found: VERIFIED_FORMAT + 1,
            supported: VERIFIED_FORMAT
        })
    );
}
