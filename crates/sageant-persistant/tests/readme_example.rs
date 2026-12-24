// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the README says about the example: the `NewChunk::new` arguments are collection, kind, content, origin and
//! source, in that order, and the store creates the database file where it is told to.

use persistant::registry::Endpoint;
use sageant::{NewChunk, Origin, Timestamp};
use sageant_persistant::PersistStore;

#[test]
fn the_new_chunk_arguments_come_back_in_the_order_the_readme_names_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sageant.db");
    let store = PersistStore::open("sqlite", &Endpoint::Path(path.clone())).unwrap();
    let chunk = store
        .put(
            NewChunk::new("notes", "note", "hello", Origin::User, "example"),
            Timestamp(1),
        )
        .unwrap();
    let got = store.get(&chunk.id).unwrap();
    assert_eq!(got.collection(), "notes");
    assert_eq!(got.kind(), "note");
    assert_eq!(got.content(), "hello");
    assert_eq!(got.origin(), Origin::User);
    assert_eq!(got.source(), "example");
    assert_eq!(got.created_at(), Timestamp(1)); // "the creation time you supply"
    // "It creates `sageant.db`": the path the example passes is where the store lives.
    assert!(path.exists(), "{} should exist", path.display());
}
