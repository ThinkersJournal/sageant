// SPDX-License-Identifier: MIT OR Apache-2.0
//! X3 stored records in the persistent store: snapshots under `q/`, the format marker, and what forget and purge
//! remove. Written before the code.

use persistant::registry::Endpoint;
use sageant::{ChunkId, Error, NewChunk, Origin, Timestamp, TrustSnapshot};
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

fn snap(id: &ChunkId, version: u32, level: &str) -> TrustSnapshot {
    TrustSnapshot::new(
        id,
        version,
        level,
        2,
        1,
        &["Findable reason text".to_owned()],
        Timestamp(7),
    )
    .unwrap()
}

fn q_keys(p: &PersistStore) -> Vec<String> {
    p.dump_all_for_test()
        .unwrap()
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| k.starts_with("q/"))
        .collect()
}

fn findable(p: &PersistStore) -> bool {
    p.dump_all_for_test()
        .unwrap()
        .iter()
        .any(|(_, v)| String::from_utf8_lossy(v).contains("Findable reason"))
}

#[test]
fn a_snapshot_is_stored_read_back_replaced_in_its_slot_and_ordered_by_version() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    p.supersede(&a, "mine again", Origin::User, "cli", Timestamp(2))
        .unwrap();
    p.record_trust(&snap(&a, 2, "unproven")).unwrap();
    p.record_trust(&snap(&a, 1, "low")).unwrap();
    p.record_trust(&snap(&a, 1, "doubtful")).unwrap();
    let all = p.trust_snapshots(&a).unwrap();
    assert_eq!(
        all.iter()
            .map(|s| (s.version(), s.level()))
            .collect::<Vec<_>>(),
        vec![(1, "doubtful"), (2, "unproven")]
    );
    assert_eq!(q_keys(&p).len(), 2);
    drop(p);
    assert_eq!(
        open(&dir).trust_snapshots(&a).unwrap(),
        all,
        "survives a reopen"
    );
}

#[test]
fn the_format_marker_rises_only_when_the_first_snapshot_is_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    assert_eq!(p.store_format().unwrap(), Some(BASE_FORMAT));
    assert!(matches!(
        p.record_trust(&snap(&a, 5, "low")),
        Err(Error::Invalid("trust version"))
    ));
    assert_eq!(
        p.store_format().unwrap(),
        Some(BASE_FORMAT),
        "a refused snapshot changes nothing"
    );
    assert!(q_keys(&p).is_empty());
    p.record_trust(&snap(&a, 1, "low")).unwrap();
    assert_eq!(p.store_format().unwrap(), Some(STORE_FORMAT));
}

#[test]
fn an_unknown_or_forgotten_chunk_has_no_snapshots_and_takes_none() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    let nobody = ChunkId::parse(&sageant::sha256_hex(b"nobody")).unwrap();
    assert_eq!(
        p.record_trust(&snap(&nobody, 1, "low")),
        Err(Error::NotFound)
    );
    assert_eq!(p.trust_snapshots(&nobody), Err(Error::NotFound));
    p.forget(&a, "me", "reason", None, Timestamp(9)).unwrap();
    assert_eq!(p.record_trust(&snap(&a, 1, "low")), Err(Error::Forgotten));
    assert_eq!(p.trust_snapshots(&a), Err(Error::Forgotten));
}

#[test]
fn forget_removes_a_chunks_snapshots_and_keeps_another_chunks() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let (a, b) = (put(&p, "mine"), put(&p, "yours"));
    p.record_trust(&snap(&a, 1, "low")).unwrap();
    p.record_trust(&snap(&b, 1, "low")).unwrap();
    assert!(
        findable(&p),
        "positive control: the reason text is there before"
    );
    assert_eq!(q_keys(&p).len(), 2);
    p.forget(&a, "me", "reason", None, Timestamp(9)).unwrap();
    assert_eq!(q_keys(&p).len(), 1);
    assert_eq!(p.trust_snapshots(&b).unwrap().len(), 1);
    p.forget(&b, "me", "reason", None, Timestamp(9)).unwrap();
    assert!(q_keys(&p).is_empty());
    assert!(!findable(&p));
}

#[test]
fn purge_removes_them_too() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    p.record_trust(&snap(&a, 1, "low")).unwrap();
    let who = sageant::PersonAuthority::from_person_action("typed");
    p.purge(&a, &who, Timestamp(9)).unwrap();
    assert!(q_keys(&p).is_empty());
    assert!(!findable(&p));
}

#[test]
fn a_snapshot_recorded_while_the_chunk_is_forgotten_is_refused_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    let r = p.record_trust_with_hook_for_test(&snap(&a, 1, "low"), &|| {
        p.forget(&a, "me", "reason", None, Timestamp(9)).unwrap();
    });
    assert_eq!(r, Err(Error::Forgotten));
    assert!(q_keys(&p).is_empty());
}

#[test]
fn a_newer_marker_refuses_snapshots_and_a_corrupt_one_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let a = put(&p, "mine");
    p.record_trust(&snap(&a, 1, "low")).unwrap();
    let key = q_keys(&p).remove(0);
    p.put_raw_for_test(&key, b"junk".to_vec());
    assert_eq!(p.trust_snapshots(&a), Err(Error::Corrupt("header")));
    // A record filed under another version's key is named too.
    p.put_raw_for_test(&key, snap(&a, 1, "low").encode());
    let wrong = key.replace("0000000001", "0000000002");
    p.put_raw_for_test(&wrong, snap(&a, 1, "low").encode());
    assert_eq!(
        p.trust_snapshots(&a),
        Err(Error::Corrupt("key does not match record"))
    );
    p.put_raw_for_test("m/format", (VERIFIED_FORMAT + 1).to_string().into_bytes());
    assert_eq!(
        p.record_trust(&snap(&a, 1, "doubtful")),
        Err(Error::StoreFormat {
            found: VERIFIED_FORMAT + 1,
            supported: VERIFIED_FORMAT
        })
    );
}

#[test]
fn the_trait_methods_do_what_the_inherent_ones_do() {
    use sageant::TrustStore;
    let dir = tempfile::tempdir().unwrap();
    let mut p = open(&dir);
    let a = put(&p, "mine");
    TrustStore::record_trust(&mut p, &snap(&a, 1, "corroborated")).unwrap();
    let all = TrustStore::trust_snapshots(&p, &a).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].level(), "corroborated");
    assert_eq!(q_keys(&p).len(), 1);
}
