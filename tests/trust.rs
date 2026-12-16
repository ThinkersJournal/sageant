// SPDX-License-Identifier: MIT OR Apache-2.0
//! X3 stored records (docs/DESIGN-WORTH-AND-TRUST.md 4.2): a trust snapshot is derived data filed against a chunk
//! version, holding a level, two counts and reasons in our own words, never content. Written before the code.

use sageant::{
    ChunkId, Error, MemoryStore, NewChunk, Origin, TRUST_MODEL, Timestamp, TrustSnapshot,
    TrustStore,
};

fn put(s: &mut MemoryStore, text: &str) -> ChunkId {
    s.put(
        NewChunk::new("c", "k", text, Origin::User, "cli"),
        Timestamp(1),
    )
    .unwrap()
    .id
}

fn reasons() -> Vec<String> {
    vec!["2 independent supporter(s), 0 independent contradiction(s)".to_owned()]
}

fn snap(id: &ChunkId, version: u32, level: &str) -> TrustSnapshot {
    TrustSnapshot::new(id, version, level, 2, 0, &reasons(), Timestamp(7)).unwrap()
}

#[test]
fn a_snapshot_round_trips_through_its_stored_form_and_decoding_checks_everything() {
    let mut s = MemoryStore::new();
    let id = put(&mut s, "x");
    let t = snap(&id, 1, "corroborated");
    assert_eq!(t.model_id(), TRUST_MODEL);
    assert_eq!(
        (t.version(), t.level(), t.supporters(), t.contradictors()),
        (1, "corroborated", 2, 0)
    );
    assert_eq!(t.reasons(), reasons().as_slice());
    let busy = TrustSnapshot::new(
        &id,
        1,
        "doubtful",
        1,
        3,
        &vec!["one of sixteen".to_owned(); 16],
        Timestamp(8),
    )
    .unwrap();
    assert_eq!((busy.supporters(), busy.contradictors()), (1, 3));
    assert_eq!(busy.reasons().len(), 16);
    assert_eq!(TrustSnapshot::decode(&busy.encode()).unwrap(), busy);
    let bytes = t.encode();
    assert_eq!(TrustSnapshot::decode(&bytes).unwrap(), t);
    // Anything but exactly what encode writes is corrupt.
    let mut trailing = bytes.clone();
    trailing.push(b'x');
    assert!(TrustSnapshot::decode(&trailing).is_err());
    assert!(TrustSnapshot::decode(&bytes[..bytes.len() - 3]).is_err());
    let text = String::from_utf8(bytes).unwrap();
    for (from, to) in [
        ("corroborated", "corroborateD"),
        ("version 1\n1\n", "version 1\n0\n"),
        ("sageant-trust/1", "sageant-trust/2"),
    ] {
        assert!(text.contains(from), "{from}");
        assert!(
            TrustSnapshot::decode(text.replace(from, to).as_bytes()).is_err(),
            "{from} -> {to}"
        );
    }
}

#[test]
fn a_snapshot_with_an_unknown_level_a_zero_version_or_unreasonable_reasons_is_refused() {
    let id = ChunkId::parse(&sageant::sha256_hex(b"x")).unwrap();
    let r = reasons();
    assert!(matches!(
        TrustSnapshot::new(&id, 1, "great", 0, 0, &r, Timestamp(1)),
        Err(Error::Invalid("trust level"))
    ));
    assert!(matches!(
        TrustSnapshot::new(&id, 0, "low", 0, 0, &r, Timestamp(1)),
        Err(Error::Invalid("trust version"))
    ));
    let many = vec!["a reason".to_owned(); 17];
    assert!(matches!(
        TrustSnapshot::new(&id, 1, "low", 0, 0, &many, Timestamp(1)),
        Err(Error::TooLarge {
            measured: 17,
            cap: 16
        })
    ));
    assert!(
        TrustSnapshot::new(
            &id,
            1,
            "low",
            0,
            0,
            &vec!["a reason".to_owned(); 16],
            Timestamp(1)
        )
        .is_ok()
    );
    let long = vec!["x".repeat(201)];
    assert!(matches!(
        TrustSnapshot::new(&id, 1, "low", 0, 0, &long, Timestamp(1)),
        Err(Error::TooLarge {
            measured: 201,
            cap: 200
        })
    ));
    assert!(TrustSnapshot::new(&id, 1, "low", 0, 0, &["x".repeat(200)], Timestamp(1)).is_ok());
    for bad in ["", "two\nlines", "tab\there"] {
        assert!(
            matches!(
                TrustSnapshot::new(&id, 1, "low", 0, 0, &[bad.to_owned()], Timestamp(1)),
                Err(Error::Invalid("trust reason"))
            ),
            "{bad:?}"
        );
    }
    for level in [
        "unrated",
        "low",
        "doubtful",
        "unproven",
        "corroborated",
        "well-corroborated",
    ] {
        assert!(
            TrustSnapshot::new(&id, 1, level, 0, 0, &r, Timestamp(1)).is_ok(),
            "{level}"
        );
    }
}

#[test]
fn recording_files_a_snapshot_per_version_and_replaces_one_in_the_same_slot() {
    let mut s = MemoryStore::new();
    let id = put(&mut s, "x");
    s.record_trust(&snap(&id, 1, "unproven")).unwrap();
    s.record_trust(&snap(&id, 1, "corroborated")).unwrap();
    let all = s.trust_snapshots(&id).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].level(), "corroborated");
    // A version the chunk has not reached is refused and changes nothing.
    assert!(matches!(
        s.record_trust(&snap(&id, 2, "low")),
        Err(Error::Invalid("trust version"))
    ));
    assert_eq!(s.trust_snapshots(&id).unwrap().len(), 1);
    // An unknown chunk is NotFound.
    let other = ChunkId::parse(&sageant::sha256_hex(b"nobody")).unwrap();
    assert!(matches!(
        s.record_trust(&snap(&other, 1, "low")),
        Err(Error::NotFound)
    ));
    assert!(matches!(s.trust_snapshots(&other), Err(Error::NotFound)));
}

#[test]
fn purging_a_live_chunk_removes_its_snapshots_and_leaves_another_chunks() {
    let mut s = MemoryStore::new();
    let (a, b) = (put(&mut s, "a"), put(&mut s, "b"));
    s.record_trust(&snap(&a, 1, "unproven")).unwrap();
    s.record_trust(&snap(&b, 1, "corroborated")).unwrap();
    assert_eq!(
        s.dump_all_text().matches("independent supporter").count(),
        2,
        "positive control"
    );
    // No forget first: purge itself must clean up, and only for the chunk purged.
    let who = sageant::PersonAuthority::from_person_action("typed");
    s.purge(&a, &who, Timestamp(9)).unwrap();
    assert_eq!(
        s.dump_all_text().matches("independent supporter").count(),
        1
    );
    assert_eq!(s.trust_snapshots(&b).unwrap().len(), 1);
    assert!(matches!(s.trust_snapshots(&a), Err(Error::NotFound)));
}

#[test]
fn forget_and_purge_remove_a_chunks_snapshots_and_leave_another_chunks() {
    let mut s = MemoryStore::new();
    let (a, b) = (put(&mut s, "a"), put(&mut s, "b"));
    s.record_trust(&snap(&a, 1, "unproven")).unwrap();
    s.record_trust(&snap(&b, 1, "unproven")).unwrap();
    assert!(
        s.dump_all_text().contains("independent supporter"),
        "positive control"
    );
    s.forget(&a, "me", "reason", None, Timestamp(9)).unwrap();
    assert!(matches!(s.trust_snapshots(&a), Err(Error::Forgotten)));
    assert_eq!(s.trust_snapshots(&b).unwrap().len(), 1);
    s.forget(&b, "me", "reason", None, Timestamp(9)).unwrap();
    assert!(!s.dump_all_text().contains("independent supporter"));
}
