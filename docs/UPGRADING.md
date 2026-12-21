# Upgrading

What to expect when you move from one release to the next. A public API item is never removed without a line here.

## 0.5.x to 0.6.0

**Nothing to change to compile, and no migration.** The store format marker and every stored record keep their form.

**`sageant import` leaves a forgotten id forgotten.** A chunk that has a tombstone in the store is skipped, whatever the file holds, and
counted in the `skipped` figure the command prints. The other chunks in the file import as before, and importing the same file again still
changes nothing.

## 0.4.x to 0.5.0

**Nothing to change to compile.** No public item was removed or renamed. No migration: 0.5.0 does not change the store format
marker or any stored record, only what `forget` and `purge` delete.

**`forget` and `purge` now remove the links made to the chunk, at the moment they run.** Before, a link another chunk had made to a
forgotten chunk stayed (`sageant links` listed it, `export` wrote it naming the forgotten id, and `sageant-trust` reported
`RefusalCase::Removed` for it). From 0.5.0 a chunk you forget keeps no relations. Chunks derived from it are still flagged for review.

**Only at forget time.** A store that forgot a chunk under 0.4.x or earlier still holds the links made to it, and for those nothing changes:
`links` lists them, `export` writes them naming the id, `sageant-trust` reports `Removed`. They are not cleaned up by upgrading.

**`sageant-trust`:** for a chunk forgotten from 0.5.0 on, a claim that lost that evidence just has less of it: it reports no refusal for it
and its independent count is the smaller one. `RefusalCase::Removed` stays in the API (older links still produce it).

**Export files** made by an older version, with such a link in them, import fine: the link is skipped when its target is not there.

## Checking a remote stub (the release after 0.5.1)

`verify_remote_link` (on `MemoryStore` and `PersistStore`) records whether a remote link's stub was checked against content a host fetched
(a `verified` mark on the stored remote link). The record keeps its form and gains the mark only when it is set (header
`sageant-remote-link/2`; an unmarked record stays `/1`), exports carry no mark and an import starts unmarked. **One way:** the first marked
record raises the store format marker to 3 (`VERIFIED_FORMAT`), and a build that does not know `/2` refuses such a store, as a 0.4.5 build
refuses one with shares or remote links. A store that never verifies anything is not changed, and there is nothing to do when upgrading.
