// SPDX-License-Identifier: MIT OR Apache-2.0
//! The store-format marker (X4, first release): a build writes `m/format` and refuses to write to a store whose marker
//! it does not know, so a later release can add records an older build would not know how to forget. Written before
//! the code.

use persistant::registry::Endpoint;
use sageant::{Error, NewChunk, Origin, Timestamp};
use sageant_persistant::{BASE_FORMAT, PersistStore, VERIFIED_FORMAT};

fn open(dir: &tempfile::TempDir) -> PersistStore {
    PersistStore::open("sqlite", &Endpoint::Path(dir.path().join("s.db"))).unwrap()
}

fn new(text: &str) -> NewChunk {
    NewChunk::new("c", "k", text, Origin::User, "cli")
}

#[test]
fn a_fresh_store_has_no_marker_until_something_is_written_then_has_this_builds() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    assert_eq!(p.store_format().unwrap(), None, "opening must not write");
    p.put(new("a"), Timestamp(1)).unwrap();
    assert_eq!(p.store_format().unwrap(), Some(BASE_FORMAT));
    let raw = p.dump_all_for_test().unwrap();
    let marker: Vec<_> = raw.iter().filter(|(k, _)| k == "m/format").collect();
    assert_eq!(marker.len(), 1, "exactly one marker record");
    assert_eq!(marker[0].1, BASE_FORMAT.to_string().into_bytes());
}

#[test]
fn a_store_from_before_the_marker_still_opens_reads_and_writes() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let id = p.put(new("a"), Timestamp(1)).unwrap().id;
    p.delete_raw_for_test("m/format");
    assert_eq!(p.store_format().unwrap(), None);
    assert_eq!(p.get(&id).unwrap().content(), "a");
    p.put(new("b"), Timestamp(2)).unwrap();
    assert_eq!(p.store_format().unwrap(), Some(BASE_FORMAT));
}

#[test]
fn a_newer_marker_refuses_every_write_but_not_reads() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    let id = p.put(new("a"), Timestamp(1)).unwrap().id;
    let newer = (VERIFIED_FORMAT + 1).to_string();
    p.put_raw_for_test("m/format", newer.as_bytes().to_vec());
    let refused = Error::StoreFormat {
        found: VERIFIED_FORMAT + 1,
        supported: VERIFIED_FORMAT,
    };
    assert_eq!(p.put(new("b"), Timestamp(2)).unwrap_err(), refused);
    assert_eq!(
        p.forget(&id, "a", "r", None, Timestamp(3)).map(|_| ()),
        Err(refused.clone())
    );
    assert_eq!(p.get(&id).unwrap().content(), "a", "reads still work");
    let after = p.dump_all_for_test().unwrap();
    assert!(
        after
            .iter()
            .any(|(k, v)| k == "m/format" && v == newer.as_bytes()),
        "a refused write leaves the newer marker alone"
    );
}

#[test]
fn a_marker_that_is_not_a_number_is_corrupt_and_refuses_writes() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    p.put(new("a"), Timestamp(1)).unwrap();
    p.put_raw_for_test("m/format", b"two".to_vec());
    assert_eq!(
        p.put(new("b"), Timestamp(2)).unwrap_err(),
        Error::Corrupt("store format")
    );
}

#[test]
fn a_marker_changed_between_the_check_and_the_write_is_caught() {
    let dir = tempfile::tempdir().unwrap();
    let p = open(&dir);
    p.put(new("a"), Timestamp(1)).unwrap();
    let newer = (VERIFIED_FORMAT + 1).to_string();
    let path = dir.path().join("s.db");
    p.set_format_hook_for_test(Box::new(move || {
        let other = PersistStore::open("sqlite", &Endpoint::Path(path.clone())).unwrap();
        other.put_raw_for_test("m/format", newer.clone().into_bytes());
    }));
    let r = p.put(new("b"), Timestamp(2));
    assert_eq!(
        r.unwrap_err(),
        Error::StoreFormat {
            found: VERIFIED_FORMAT + 1,
            supported: VERIFIED_FORMAT
        }
    );
}

#[test]
fn the_error_names_both_numbers_and_never_a_chunk() {
    let e = Error::StoreFormat {
        found: 3,
        supported: 1,
    };
    assert_eq!(
        e.to_string(),
        "store format 3 is newer than this build supports (1); upgrade sageant to write to it"
    );
}
