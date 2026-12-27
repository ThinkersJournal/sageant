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

/// `Debug` is the only reader of the backend id: it must name the backend the store was opened on, so a log line says
/// which backend a store is on. A `persistant` that changes what `id()` returns shows red here.
#[test]
fn the_debug_text_names_the_backend_the_store_was_opened_on() {
    let dir = tempfile::tempdir().unwrap();
    let p = PersistStore::open("sqlite", &Endpoint::Path(dir.path().join("sageant.db"))).unwrap();
    let text = format!("{p:?}");
    assert!(text.starts_with("PersistStore {"), "got {text}");
    assert!(text.contains("backend: \"sqlite\""), "got {text}");
}

/// `kv.put` and `kv.delete` are called only by the test hooks. A raw put must be stored whole, a second put under the
/// same key must replace it, and a delete must remove exactly that key and no other; deleting a key that is not there
/// must change nothing.
#[test]
fn a_raw_put_is_stored_replaced_and_deleted_by_its_own_key_only() {
    let dir = tempfile::tempdir().unwrap();
    let p = PersistStore::open("sqlite", &Endpoint::Path(dir.path().join("sageant.db"))).unwrap();
    let find = |key: &str| {
        p.dump_all_for_test()
            .unwrap()
            .into_iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    };
    p.put_raw_for_test("pin/a", b"one".to_vec());
    p.put_raw_for_test("pin/b", b"other".to_vec());
    assert_eq!(find("pin/a"), Some(b"one".to_vec()));
    p.put_raw_for_test("pin/a", b"two".to_vec());
    assert_eq!(find("pin/a"), Some(b"two".to_vec()), "a put replaces");
    let before = p.dump_all_for_test().unwrap();
    p.delete_raw_for_test("pin/missing");
    assert_eq!(
        p.dump_all_for_test().unwrap(),
        before,
        "a delete of nothing changes nothing"
    );
    p.delete_raw_for_test("pin/a");
    assert_eq!(find("pin/a"), None, "the deleted key is gone");
    assert_eq!(
        find("pin/b"),
        Some(b"other".to_vec()),
        "the other key stays"
    );
}

mod text {
    use persistant::registry::Endpoint;
    use sageant::{ChunkId, ChunkRef};
    use sageant_lexical::TextIndex;
    use sageant_persistant::PersistTextIndex;

    fn id(n: u16) -> ChunkId {
        ChunkId::parse(&format!("{n:04x}").repeat(16)).unwrap()
    }

    /// `postings` reads the text layer in pages of 256 and follows `next`: a term in more chunks than one page must
    /// come back once per chunk.
    #[test]
    fn a_term_in_more_chunks_than_one_postings_page_returns_one_posting_each() {
        for backend in ["sqlite", "sqlite-secure"] {
            let dir = tempfile::tempdir().unwrap();
            let mut ix =
                PersistTextIndex::open(backend, &Endpoint::Path(dir.path().join("t.db"))).unwrap();
            let chunks = 600u16; // more than two pages
            for n in 0..chunks {
                ix.index(
                    &ChunkRef {
                        id: id(n),
                        version: 1,
                    },
                    "shared",
                )
                .unwrap();
            }
            let postings = ix.postings("shared").unwrap();
            assert_eq!(
                postings.len(),
                usize::from(chunks),
                "{backend}: one posting per chunk across pages"
            );
        }
    }

    /// `remove` deletes the chunk's documents 100 at a time (`plain_remove`, and the erasing call on `sqlite-secure`):
    /// a chunk with more versions than one round leaves none of them, and leaves the other chunk's.
    #[test]
    fn removing_a_chunk_with_more_versions_than_one_round_removes_them_all_and_only_them() {
        for backend in ["sqlite", "sqlite-secure"] {
            let dir = tempfile::tempdir().unwrap();
            let mut ix =
                PersistTextIndex::open(backend, &Endpoint::Path(dir.path().join("t.db"))).unwrap();
            let versions = 250u32; // more than two rounds of 100
            for v in 1..=versions {
                ix.index(
                    &ChunkRef {
                        id: id(1),
                        version: v,
                    },
                    "alpha beta",
                )
                .unwrap();
            }
            ix.index(
                &ChunkRef {
                    id: id(2),
                    version: 1,
                },
                "alpha",
            )
            .unwrap();
            assert_eq!(
                ix.stats().unwrap().docs,
                u64::from(versions) + 1,
                "{backend}: setup"
            );
            ix.remove(&id(1)).unwrap();
            assert_eq!(
                ix.stats().unwrap().docs,
                1,
                "{backend}: every version of chunk 1 is gone, chunk 2 stays"
            );
            assert_eq!(
                ix.postings("beta").unwrap().len(),
                0,
                "{backend}: no term of the removed chunk is left"
            );
            assert_eq!(
                ix.postings("alpha").unwrap().len(),
                1,
                "{backend}: the other chunk's term is left"
            );
        }
    }
}
