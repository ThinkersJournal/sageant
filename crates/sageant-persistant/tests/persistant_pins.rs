// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pins on what this crate asks of `persistant`, so a newer `persistant` that changes one shows red here. The 0.30 port
//! compiled with no source change; these tests say the behaviour did not change either, one per call path not already
//! pinned by `choose`, `erase`, `atomicity` and `lifecycle`.

use persistant::registry::Endpoint;
use sageant::{Filter, MemoryStore, NewChunk, Origin, Reader, Timestamp};
use sageant_persistant::PersistStore;

fn new(text: &str) -> NewChunk {
    NewChunk::new("notes", "note", text, Origin::User, "cli")
}

/// `list` reads every chunk through `ordered_scan_values` in pages of 256 and follows `next`. More chunks than one page
/// must come back once each, in the order the in-memory reference gives.
#[test]
fn a_listing_longer_than_one_scan_page_returns_every_chunk_once_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let p = PersistStore::open("sqlite", &Endpoint::Path(dir.path().join("sageant.db"))).unwrap();
    let mut m = MemoryStore::new();
    let total = 600; // more than two pages
    for i in 0..total {
        let text = format!("chunk number {i}");
        p.put(new(&text), Timestamp(i)).unwrap();
        m.put(new(&text), Timestamp(i)).unwrap();
    }
    let from_persist = p.list(&Filter::new()).unwrap();
    let from_memory = Reader::list(&m, &Filter::new()).unwrap();
    assert_eq!(
        from_persist.len(),
        total as usize,
        "no chunk is skipped or repeated across a page"
    );
    assert_eq!(
        from_persist, from_memory,
        "same chunks, same order as the reference"
    );
}
