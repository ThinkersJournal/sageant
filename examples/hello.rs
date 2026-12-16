// SPDX-License-Identifier: MIT OR Apache-2.0
use sageant::{Error, MemoryStore, NewChunk, Origin, Timestamp};
fn main() {
    let mut store = MemoryStore::new();
    let note = NewChunk::new("notes", "note", "Owls hunt at night", Origin::User, "field guide");
    let id = store.put(note, Timestamp(1)).unwrap().id; // every version is kept
    assert_eq!(store.get(&id).unwrap().content(), "Owls hunt at night");
    store.forget(&id, "me", "asked", None, Timestamp(2)).unwrap(); // content gone, a tombstone left
    assert_eq!(store.get(&id).unwrap_err(), Error::Forgotten);
}
