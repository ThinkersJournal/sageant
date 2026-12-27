// SPDX-License-Identifier: MIT OR Apache-2.0
use sageant::{Error, MemoryStore, NewChunk, Origin, Timestamp};
fn main() {
    let mut s = MemoryStore::new(); // in memory: gone when the program ends
    let note = NewChunk::new("notes", "note", "Owls hunt at night", Origin::User, "me"); // a chunk is one stored note
    let id = s.put(note, Timestamp(1)).unwrap().id; // every version is kept
    assert_eq!(s.get(&id).unwrap().content(), "Owls hunt at night");
    s.forget(&id, "me", "asked", None, Timestamp(2)).unwrap(); // the text can no longer be read; a marker stays
    assert_eq!(s.get(&id).unwrap_err(), Error::Forgotten);
}
