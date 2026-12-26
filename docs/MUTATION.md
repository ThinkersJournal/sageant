# Mutation run (ROADMAP row 3 exit)

Tool: `cargo-mutants` 27.1.0, `cargo mutants --all-features --no-shuffle -j 2`, over the in-memory store and every
trait at `main` 1931085 (0.0.11) plus this PR's tests. 313 mutants per run.

| Run | Code | Tested | Caught | Missed | Unviable | Timeout |
|---|---|---|---|---|---|---|
| 1 | `main` 1931085, before `tests/mutation_kills.rs` | 313 | 236 | 19 | 57 | 1 |
| 2 | same source, with `tests/mutation_kills.rs` | 313 | 252 | 3 | 57 | 1 |

`tests/mutation_kills.rs` adds 10 tests, one or more per surviving mutant: error messages, `Actor` getters,
`ChunkId::as_str`, `Query::filter_ref`, first-duplicate-wins in `DefaultFuser`, `len`/`is_empty`, store `Debug` (never
shows content), the `Reader` link methods, `flag_derived_from` (right kind and right target both required), and
all-non-ASCII text in `check_text`. Those mutants were missed, so there was no red state to write first; run 2 is the
evidence they are now caught.

## The 3 remaining misses are equivalent mutants

All three replace `^` with `|` in SHA-256's `compress` and cannot change any output:

- `src/sha256.rs:31` `ch = (e & f) ^ (!e & g)`: the two terms are never set in the same bit (`e` against `!e`), so
  `^` and `|` agree.
- `src/sha256.rs:38` (two mutants) `maj = (a & b) ^ (a & c) ^ (b & c)`: where two of the three terms are set, all three
  are, and `1 ^ 1 ^ 1 = 1 = 1 | 1 | 1`; with one or none set the operators agree.

The `^` mutants in the sigma functions (lines 30 and 37 and the schedule) are not equivalent and were caught.

## The 1 timeout

`src/sha256.rs:67` `%` to `+` in `sha256_hex` makes the padding loop run for a very long time; the run killed it at the
timeout. A hang is a detected change, so it is counted as caught for the purposes of this record; it is listed
separately because the tool does.

## Re-running

```
cargo mutants --all-features --no-shuffle -j 2 --output <dir>
```

about 30 minutes on the lane's machine. The `redactant` and `nfc` feature code is included by `--all-features`.

# Mutation run (ROADMAP row 4 exit)

Tool: `cargo-mutants` 27.1.0, `cargo mutants --all-features --no-shuffle -j 2 --workspace`, over the whole workspace
(`sageant`, `sageant-lexical`, `sageant-persistant`) at `main` d580c81 (0.3.1). 712 mutants, 62 minutes on the lane's
machine.

| Run | Code | Tested | Caught | Missed | Unviable | Timeout |
|---|---|---|---|---|---|---|
| 3 | `main` d580c81, before the kill tests below | 712 | 551 | 36 | 119 | 6 |
| 3b | same source plus this PR's tests, only the 160 mutants in the functions that had misses or hangs | 160 | 143 | 0 | 12 | 5 |

(Runs 1 and 2 above are row 3's, over the core only.) Run 3b used `--re` over the names of the functions below; the
mutants outside that filter were not re-run, because the new tests cannot make a caught mutant uncaught.

## The 36 misses, and what killed them

All were missed, so there was no red state to write first; run 3b is the evidence they are now caught.

| Misses | Where | Killed by |
|---|---|---|
| 6 | `Filter::confidence_filter`, `includes_superseded`, `limit_value` (public accessors the stores rely on) | `tests/mutation_kills_row4.rs`: each accessor, set and unset |
| 2 | `Cursor::finish` (`Ok(())`) and `Chunk::decode`'s `||` (version 0, empty collection, empty kind) | the same file: exact `Corrupt("fields")` and `Corrupt("trailing bytes")` for chunk, link, audit entry and tombstone |
| 1 | `MemoryIndex::drop_doc` (`!` deleted from the `retain`) | `crates/sageant-lexical/tests/mutation_kills.rs`: re-indexing or removing one document leaves other documents' postings |
| 6 | `ln_ratio_micro`: range guards and the small-ratio branch | the same file: each guard alone, and ratios below 1/4 against known values |
| 3 | `bm25_milli`: the empty-corpus guard and `2 * n + 1` | a fixed-answer index for each guard, and a float BM25 cross-check with the term in three of six documents |
| 2 | `PersistStore::load` and `history`: `\|\|` to `&&` in the key-versus-record check | `crates/sageant-persistant/tests/mutation_kills.rs`: another chunk's record, then the same chunk's other version, stored under a key |
| 1 | `PersistStore::check_cap`: `>` to `>=` | a write exactly at the cap is allowed, one byte over is not |
| 2 | `Debug` for `PersistStore` and `KvTextIndex` | Debug output names the type and backend and never shows content |
| 3 | `Reader for PersistStore`: `history`, `links_from`, `links_to` | served through `&dyn Reader` and compared with what was stored |
| 7 | `dump_all_for_test` | exact key list after one put. This also exposed a real weakness: the forget test's "nothing left in storage" check would have passed on an empty dump |

3 more are the SHA-256 equivalents already recorded in run 2 (`src/sha256.rs:31` and `:38` twice, `^` to `|`); they
are not in run 3b's filter and remain missed for the reason given there.

## The 6 timeouts

`src/sha256.rs:67` `%` to `+` in `sha256_hex` makes the padding loop run for a very long time (as in run 2). Five more
are in `PersistStore::list`'s regrouping loop (`<` to `<=`, `<` to `==`, `<` to `>`, `==` to `!=`, `+=` to `*=`): they
stop the loop advancing, so the listing hangs. A hang is a detected change and is counted as caught for this record;
the tool lists it separately, and so do we. Run 3b reproduced the five `list` hangs.

## Re-running

```
cargo mutants --all-features --no-shuffle -j 2 --workspace --output <dir>
```

about an hour on the lane's machine for the workspace.

# Mutation run 4 (after the persistent store, MCP server and CLI)

Tool: `cargo-mutants` 27.1.0, `cargo mutants --all-features --no-shuffle -j 2 --workspace`, at `main` 1dcaf8c (0.3.15, Windows).
**1010 mutants, 3 hours.**

| Run | Code | Tested | Caught | Missed | Unviable | Timeout |
|---|---|---|---|---|---|---|
| 4 | `main` 1dcaf8c, before this PR's tests | 1010 | 740 | 108 | 155 | 7 |
| 4b | this PR's tests, only the 130 mutants in the functions that had misses (`--re`) | 130 | 108 | 18 | 2 | 2 |
| 4c | the `snippet` and `walk` mutants again after fixing one test and tightening another | 11 | 4 | 4 | 0 | 3 |

(Run 3, over 712 mutants before the CLI and the MCP server existed, is above.) The tests below were written **after** the run
named the survivors, so there was no red state for them; runs 4b and 4c are the evidence they now catch what they were
written for.

## The 108 misses, grouped, and what killed them

| Where | Misses | What was untested | Kill test |
|---|---|---|---|
| `sageant-cli` `add` and its `walk` | 21 | the summary counters; the "must still resolve inside the folder" guard (`starts_with` replaced by `true`) | exact summary lines for each kind of skip; the guard moved into `resolves_inside` and unit-tested with a `..` path that looks inside but resolves outside; a directory link is asserted to count as a link |
| `sageant-cli` `import`, `export`, `origin_from` | 11 | every origin except User and the import/export counters | every origin round-trips; exact "imported N chunks (M versions), L links; skipped S" and "exported N records" |
| `sageant-cli` `app.rs` | 15 | the default home, the 60-character cut, `reindex`'s count, the `[archived]` mark, `search`'s rebuild, the purge confirmation word, the audit actor from `USER`/`USERNAME` | tests for each (default home from the platform variables and the error when none is set; 60 vs 61 characters; `reindex` count; archived marker; search heals a deleted index; `xyzzy` refused; the actor is read from the environment via the audit log) |
| `sageant-mcp` | 43 | every error code but a few, `origin_from`/`confidence_from`/`status_name`, `fit`, the byte budget on `list`/`search`/`history`/`envelope`, `get_info`, `Debug`/`Display` | the budget loop became one function (`within_budget`) with exact boundary tests; `fit` tests at exact boundaries, multi-byte and escaped text; every `ToolError` code and message; list filters by each origin and each confidence; whole-envelope size under the budget; each search and history item capped at half the budget; the server advertises tools and its instructions over a real session |
| `sageant-persistant` | 15 | `bumped` (the link generation counter), `Chosen`, `explain_backend`, `choose_backend`'s two refusals, the purge hook, purge's conflict | generation values checked exactly after three links; a link landing mid-forget when the chunk already had links; a link that closes a cycle through a chunk in the middle of the path only; hooks run exactly once and the purge or forget really happens; Conflict on a purge or forget whose chunk got a new version; unit tests for `Chosen`, `explain_backend`, `choose_backend`, `bumped` |
| `src/sha256.rs` | 3 | (none: equivalent, see below) | |

The mutation run found one real weakness in my own tests of the new code: the cycle guard on chunks in the middle of a path
(the generation read for every chunk the check visits) was not exercised by any test, because every earlier race touched the
chunk being linked from. Another: the purge test passed even if its test hook did nothing.

## Survivors that are equivalent, or cannot be reached

- `src/sha256.rs:31` and `:38` (three mutants), `^` to `|` in `compress`: the same three as run 2, for the same reason.
- `Grants::read_only -> Default::default()`: `read_only()` *is* `Self::default()`.
- `fit`, `bounds.len() - 1` to `+ 1` or `/ 1` (two mutants): that value is only a sentinel for "does not fit" and the binary search
  never reads the element it points at.
- `search`, `&&` to `||` in the "rebuild the index" condition: it then rebuilds on every search of a non-empty store instead of
  only when the index is empty. Rebuilding is idempotent, so no output differs.
- `walk`, the `outside` and `other` counters (`+=` to `-=`/`*=`, four mutants, still missed in run 4c) and `add`'s `outside` counter
  and two `unreadable` counters on an I/O error: they count a directory entry that resolves outside the folder after the
  link check has passed, a file kind that is neither file, directory nor link (a socket, a device), or a read error. Each needs a
  race, a special file or a failing disk to reach; the safe behaviour (skip it) is tested, the number printed is not.

## Timeouts

Seven in run 4, counted as detected because a hang is a detected change (the tool lists them separately, and so do we):
`fit`'s binary-search loop (two) and `PersistStore::list`'s regrouping loop (five, as in run 3). Run 4b re-ran the two `fit`
ones; run 4c produced three more in `walk`.

## Limits of this record

- Run 4 was on Windows. The Unix-only symlink-to-file test (`add_never_follows_a_symlink_to_a_file_outside_the_folder`) and the
  Unix link-count test ran on the Linux and macOS CI jobs, not in this run.
- Runs 4b and 4c re-ran only the functions that had survivors, not all 1010 mutants: a new test cannot make a caught mutant
  uncaught, but a refactor (`within_budget`, `resolves_inside`, `chosen_from`) adds new mutants that run 4b only covered where
  they sit inside a re-run function name.
- The tests were written after the survivors were known.

## Re-running

```
cargo mutants --all-features --no-shuffle -j 2 --workspace --output <dir>
```

about three hours on the lane's machine for the workspace; add `--re '<function names>'` to re-run only some.

# Mutation run 5 (code changed since run 4)

`cargo mutants --all-features --no-shuffle -j 2 --workspace --in-diff <diff of 1dcaf8c..8e69825>` on `main` 8e69825 (0.3.17,
Windows). **This is not a full run:** it mutates only the lines changed since run 4's base (the #37 refactors, erase-on-forget in
0.3.15's successor #38 and their tests' neighbours). 93 mutants, 26 minutes: **65 caught, 10 missed, 18 unviable, 0 timeouts.**

| Misses | Where | What was untested | Kill test |
|---|---|---|---|
| 5 | `PersistStore::finish_erasing` (`+=` to `*=`), `KvTextIndex::finish_erasing` (`Ok(0)`, `Ok(1)`, `!=` to `==`, two counters) | that the function returns how many copies it erased, and that it does nothing on a backend that zeroes on delete | a store with three forgotten two-version chunks whose erasing was interrupted returns 6 and then 0; an index removal stopped after its atomic step returns 10 then 0; a `sqlite-secure` index returns 0 |
| 4 | `add`'s `outside` (walk, add) and `unreadable` counters | a count for a path that needs a race, a special file or a failing disk | none: equivalent in practice, as in run 4 |

The run's most important result was not a survivor but a failing kill test: the test that counted `finish_erasing` also
asserted the files were clean after forgetting three chunks, and they were not. That exposed that 0.3.17's claim that `sqlite`
and `sqlite-full` erase was wrong (SQLite leaves stale fragments after page splits); see the 0.3.18 CHANGELOG entry and the README
table. The claim is withdrawn and a test pins the measured limit.

Limits: diff-scoped, so unchanged code was not re-run; written after the survivors were known; Windows only.

# Mutation run 6 (the atomic erased forget, 0.3.19)

`cargo mutants --all-features --no-shuffle -j 2 --workspace --in-diff <changes against main bcc27f8>` (Windows). **Diff-scoped, not a
full run:** only the lines changed by the move to `BatchOp::DeleteErased` and PersistAnt 0.18.21. 41 mutants, 10 minutes: **22
caught, 6 missed, 13 unviable.** A re-run of the missed functions (9 mutants, 5 minutes) after the kill tests below: 7 caught, 2 missed.

| Missed | What was untested | Kill test |
|---|---|---|
| `refuse_erased_batches_for_test -> ()` (store, index) | the fallback tests passed even if the refusal was never simulated | `overwrites_on_forget_for_test` / `overwrites_on_remove_for_test`: a plain `sqlite` store starts out asking for overwriting deletes and after the refusal uses plain ones |
| `KvTextIndex::open`, `!=` to `==` | the overwrite default on a backend that does not zero | the index at 3 documents is fully overwritten on `sqlite` and `sqlite-full` (it is not with the overwrite off) |
| `KvTextIndex::batch`, `&&` to `||` | the simulated refusal fired for batches that ask for no overwrite | indexing a document while refusals are simulated still succeeds |

**Still missed, equivalent:** `match guard erased -> true` in `PersistStore::batch` and `KvTextIndex::batch` (two mutants): the fallback arm is
guarded by "this batch asked for an overwrite"; with the guard always true, a batch that asked for none and failed as unsupported would be
retried with the same plain operations and fail the same way.

Limits: diff-scoped; kill tests written after the survivors were known; Windows only.

# Mutation run 7 (search index on PersistAnt's text index, 0.3.23)

`cargo mutants --all-features --no-shuffle -j 2 --workspace --in-diff <changes against main 7576bd3>` (Windows). **Diff-scoped, not a full
run.** 26 mutants, 9 minutes: **17 caught, 2 missed, 7 unviable.** The two misses were both in `App::open`'s `rebuild` condition
(`old.exists() || !new.exists()`); two kill tests were written afterwards (a store whose index files are all gone is rebuilt by the first
command, whichever it is; an old index beside a new one means the new one may be half built and is rebuilt) and the function re-run
(3 mutants): 2 caught, 1 missed.

**Still missed, equivalent in behaviour:** `delete !` in `rebuild` (`old.exists() || new.exists()`). With no old file and no new file it
skips the rebuild, but `put` and `search` already rebuild an empty index from a non-empty store, so the result is the same (checked by
hand with the mutant: the second `put` after deleting `index2.db` still leaves a two-chunk search); with a new file and no old one it
rebuilds on every open, which costs time and changes no answer. Not a test gap in behaviour, a performance difference nothing observes.

Limits: diff-scoped; kill tests written after the survivors were known; Windows only.

# Mutation run 8 (worth-v1, X1 slice 1)

`cargo mutants -p sageant --all-features --no-shuffle -f src/worth.rs -j 2` (Windows, branch `work/phase1-design`). **File-scoped to
`src/worth.rs`, not a full run.** 30 mutants, 25 minutes: **28 caught, 0 missed, 2 unviable.** The tests (`tests/worth.rs`) were written
before the code and fail to compile without it (the red state); six hand-made sabotages of the implementation (evidence links counted
as loose, structural cap removed, a changed weight, link touches ignored, a changed stability cap, age measured from creation only) each
failed at least one test. No kill tests were needed afterwards.

Limits: file-scoped; Windows only; the 2 unviable mutants did not compile and say nothing about the tests.

# Mutation run 9 (worth snapshots, X1 slice 2)

Two filtered runs (Windows, branch `work/phase1-design`), `-j 2`, `--no-shuffle`, **not full runs**:
- `cargo mutants -p sageant --all-features --re '(?i)worth'`: 62 mutants, 7 minutes: **53 caught, 0 missed, 9 unviable**.
- `cargo mutants -p sageant-persistant --all-features --re '(?i)worth|scan_keys|removal_ops'`: 26 mutants, 15 minutes: **18 caught, 0 missed, 8 unviable**.

The tests (`tests/worth_store.rs`, `crates/sageant-persistant/tests/worth.rs`) were written before the code; they failed to compile
without it, which is a weaker red than a failing assertion. Five hand sabotages were each caught: `forget` leaving the `w/` keys, the
generation write removed from `record_worth` (a first attempt that rewrote the same value did not change state and was not caught; it
was a bad sabotage, redone), the `record_worth` head requirement removed, `MemoryStore::forget` keeping snapshots, and the key-versus-record
check removed. No kill tests were needed afterwards.

Limits: regex-filtered by mutant name, so code that does not carry "worth" in its name (the shared codec helpers, `scan_keys` aside) is not
covered here; Windows only; the unviable mutants did not compile and say nothing about the tests.

## Run 10: X2 decay (0.4.1)

Windows, `-j 2`, `--no-shuffle`, `--workspace`, files `src/decay.rs`, `crates/sageant-persistant/src/decay.rs` and `crates/sageant-cli/src/app/maintain.rs`, **not a full run**. The first attempt was void (103 of 110 unviable: the version was bumped while it ran, so every build named a package that no longer existed); rerun on the settled tree: 110 mutants, **91 caught, 13 missed, 6 unviable**. Ten misses were real gaps and got tests (the default half-life, the inflow window's first instant and zero, stopping exactly at the target, a `cites` or `related` link not holding a chunk back, `unpin`, the regime words); the last gap was a test of my own whose right and wrong answers were both 10 bytes, fixed and rerun (`report`: 30 mutants, 29 caught, 1 unviable). Tests were written before the code.

Accepted, not caught (4): the failed-archive count and its exit (`maintain.rs` `+=` twice and `> 0`), which only runs when an archive fails mid-apply, and `parse_budget`'s `> 0` filter on a stored budget, which only a hand-corrupted record reaches. Neither can be reached from a test without a fault-injecting store.

## Run 11: sageant-trust, the X3 mapper (0.4.3)

Windows, `-j 2`, `--no-shuffle`, `--workspace`, file `crates/sageant-trust/src/lib.rs` only, **not a full run**. 47 mutants: first run 34 caught, 2 missed, 11 unviable. The misses were the refusal reason text (only checked for being non-empty) and the `Debug` output (untested); both got exact assertions, and the rerun caught every viable mutant (36 caught, 0 missed, 11 unviable). Tests were written before the code. coderipper MOD-011 on the committed tree: no issues (0.48.1).

## Run 12: the store-format marker (0.4.5)

Windows, `-j 2`, `--no-shuffle`, `--all-features`, file `crates/sageant-persistant/src/lib.rs` only, **not a full run**. 270 mutants over the whole file: 202 caught, 61 unviable, 2 missed, 5 timeouts. One miss was in my code: `marker_moved` scanned for the marker's `Require` and a guard on it was equivalent; the function was removed (the batch now compares the marker it read with the marker now) and the marker functions rerun: 21 mutants, 20 caught, 1 missed. The remaining miss, `erased` as the guard of the refused-erase fallback in `batch_unchecked`, is in code this change only moved: it needs a backend that refuses a non-erasing batch, which no test store does. The other 5 timeouts and 4 misses are in `PersistStore::list` (the version-run loop), which this change does not touch; its mutants make the loop stop or not stop, so they time out or equal the original. Accepted, not caught (1 of mine, 1 moved, 9 in untouched code). Tests were written before the code (`tests/format.rs`).

## Run 13: the X4 address types (0.4.6)

Windows, `-j 2`, `--no-shuffle`, `--all-features`, `-p sageant`, file `src/address.rs` only, **not a full run**. 36 mutants: 27 caught, 9 unviable, 0 missed, 0 timeouts. Tests (`tests/address.rs`, 12) were written before the code and failed to compile until it existed.

## Run 14: the X4 records (0.4.8)

Windows, `-j 2`, `--no-shuffle`, `--all-features`, **not a full run**: the code this release added, selected by function name. Core (`src/remote.rs`, `RemoteLink` in `src/record.rs`): 34 mutants, 28 caught, 5 unviable, 1 missed. Persistent store (`graph_id`, `raise_format`, `link_remote`, `remote_links_from`/`_to`, `scan_remote`, the two key builders, `removal_ops`, `mark_format`, `check_format`): 21 mutants, 14 caught, 6 unviable, 1 missed. Both misses were mine and are killed: a stub with a label and an empty snippet (the decoder's "no stub" test used `&&`), and a reverse entry filed under the right graph but the wrong chunk, or the reverse (the check used `||`). The reruns: 3 mutants, 2 caught, 1 unviable; and 5 mutants, 4 caught, 1 unviable. Tests were written before the code.

## Run 15: X3 levels (0.4.7)

Windows, `-j 2`, `--no-shuffle`, `-p sageant-trust`, file `crates/sageant-trust/src/levels.rs` only, **not a full run**. First run: 61 mutants, 39 caught, 5 unviable, 17 missed. Eleven of the misses were arithmetic on a probability that only the configured-prior path used and nothing read (a dead computation: deleted), four were the proposed values (a test now pins them), and the rest were the exact-baseline boundary, the "contradicted but outweighed" cap, the reason for an unrated claim and the contradiction count (each now has a test). Rerun: 53 mutants, 47 caught, 5 unviable, 1 missed (`independent_contradictors -> 1`), killed by asserting a count of 2 (rerun of that function: 2 caught). Nothing left uncaught or untried.

## Run 16: X3 stored records (0.4.9)

Windows, `-j 2`, `--no-shuffle`, `--all-features`, `-p sageant -p sageant-persistant -p sageant-trust`, functions matching `trust` (case-insensitive) only, **not a full run**. First run: 150 mutants (including the 0.4.7 levels code, already covered by run 15); the 8 misses in this release were the reason-count boundary in `TrustSnapshot::decode`, the `contradictors` and `reasons` accessors and the two `PersistStore` trait methods. Killed by a 16-reason round trip, a snapshot with three contradictions and sixteen reasons, and a test that goes through the trait. Rerun over `sageant` and `sageant-persistant`: 49 mutants, 42 caught, 7 unviable, 0 missed. Nothing left uncaught or untried.

## Run 17: X3 display, the CLI `trust` command

Windows, `-j 2`, `--no-shuffle`, `-p sageant-cli`, file `crates/sageant-cli/src/app.rs`, functions matching `trust` or `get` only, **not a full run**. 6 mutants: 6 caught, 0 missed, 0 unviable, 0 timeouts. Tests: `crates/sageant-cli/tests/cli.rs` (the four `trust` tests).

## Run 18: X5 sharing

Windows, `-j 2`, `--no-shuffle`, `--all-features`, `-p sageant -p sageant-persistant -p sageant-cli`, functions matching `share` (case-insensitive) only, **not a full run**. First run: 54 mutants, the 6 misses all in `Share::encode` and `Share::decode` (the core crate's tests never read a stored share, only the persistent crate's did, and each package's mutants run only its own tests). Killed by a core round-trip test with a pinned and a floating share, an empty collection, a pin of 0, a changed header, trailing bytes and a non-canonical time. Rerun of `Share::` over `sageant`: 16 mutants, 13 caught, 3 unviable, 0 missed. Nothing left uncaught or untried.

## Run 19: `sageant search --collection` (X5)

Windows, `-j 2`, `--no-shuffle`, `--all-features`, `-p sageant-cli`, lines of `search` only, **not a full run**. 10 mutants: 7 caught, 3 missed, all in the older "index is empty but the store is not" guard at the top of `search` (not the new code), which no test reached because `App::open` already rebuilds a missing index. Killed 2 of the 3 with a test that gives a store a populated store file and an empty index file (and a store with nothing in it). Rerun of that line: 4 mutants, 3 caught, 1 missed. **Not killed, equivalent:** `&&` to `||` makes the guard rebuild the index whenever the store is non-empty, not only when the index is empty; a rebuild is idempotent, so output is identical and only the cost differs. Separately, the first (cut-off) run showed one miss in `utc` (`/` to `%`, `app.rs` line 691), in the older history-time code, not touched here.

## Run 20: `unlink_remote` (X4)

Windows, `-j 2`, `--no-shuffle`, `--all-features`, `-p sageant-persistant`, functions matching `unlink_remote` only, **not a full run**. cargo-mutants found 1 mutant (the whole body replaced by `Ok(())`), caught. The function has no operators of its own for it to mutate; its guards (local address, missing link, forgotten source, audit text, both deletes) are pinned by the three tests in `tests/unlink_remote.rs`, and removing the reverse-record delete by hand fails one of them.

## Run 21: export version 2 and shares (X5)

Windows, `-j 2`, `--no-shuffle`, `--all-features`, `-p sageant-cli`, file `crates/sageant-cli/src/app/exchange.rs` only, **not a full run**. 58 mutants: 53 caught, 3 unviable, 2 missed, both `+=` on the skipped counter for a share that is already there. Killed by asserting the exact skipped count (3: two chunk versions and the share) on re-import. Rerun of that line: 3 mutants, 3 caught. Nothing left uncaught or untried in this file.

## Run 22: remote links in export and import (X4)

Windows, `-j 2`, `--no-shuffle`, `--all-features`, `-p sageant-cli`, file `crates/sageant-cli/src/app/exchange.rs` only, **not a full run**. 69 mutants: 66 caught, 3 unviable, 0 missed. Nothing left uncaught or untried in this file.

## Run 23: the first full-workspace run (main 62c9456, 0.4.15)

Windows, `-j 2`, `--no-shuffle`, `--all-features`, `cargo mutants --workspace` over every crate, **a full run**: **1628 mutants** (listed first with `--list`), took 3 h. **1344 caught, 234 unviable, 43 missed, 7 timeouts** (1344 + 234 + 43 + 7 = 1628). Several `#[cfg(unix)]` tests did not run on this host, so a miss may be killed on Linux CI; that is not claimed.

**Killed (20 of the 43), by new tests, each seen failing under its own mutant by re-running cargo-mutants on the functions concerned (`Action::parse`/`MemoryStore::purge`: 21 mutants, 20 caught, 1 unviable; `parse_budget`: 5 of 5 caught; `utc`/`list`/`add`: 94 mutants, 89 caught, 4 missed, 1 unviable):**
`lifecycle.rs:274` the `"unlink"` arm of `Action::parse` (the audit-name round trip now lists Share, Unshare and Unlink); `store.rs:285` the trust cleanup in `MemoryStore::purge` (a test purges a live chunk and checks another chunk's snapshots stay); `app.rs:611` the archived-share check in `list`; fourteen mutants in `utc` (`app.rs:707` to `712`), by 17 instants computed independently with Python, including leap days and month and year boundaries; `add.rs:145` two mutants (a file whose text is not NFC counts as unreadable); `decay.rs:30` `parse_budget` accepting 0 (a stored budget of 0 is corrupt).

**Not reproduced on the rerun:** `add.rs:104` `+= to *=` was not reported missed (the group had 1 unviable; I did not find out which).

**Not killed (22), with the reason:**
- Same behaviour as the original, so no test can tell them apart: `sha256.rs:31` and `:38` (3 mutants: `^` to `|` on the choose and majority functions, whose bits are disjoint or whose OR is the majority); `sageant-mcp` `Grants::read_only` to `Default::default()` (it is `default()`); `app.rs:634` `&&` to `||` in the empty-index guard (the rebuild is idempotent); `app.rs:278` removing `!` in `App::open` (`search` rebuilds a missing index itself); `sageant-mcp` `fit` at `lib.rs:249` (2 mutants: a larger search range that no probe reaches, because the whole text is known not to fit); `app.rs:700` `utc` fallback `unwrap_or(i64::MAX / 2)` (unreachable: a `u64` of seconds over 86 400 always fits).
- Need a condition the tests cannot make here: `add.rs:64`, `:75`, `:80` (6 mutants: metadata unreadable mid-walk, a junction resolving outside, special file types), `:104` `-=` (a file resolving outside between walking and reading), `:113` (2 mutants: a read error on a file that opened); `maintain.rs:103` and `:106` (3 mutants: need an archive step that fails, so fault injection); `persistant lib.rs:646` the `erased` guard to `true` (differs only when a backend refuses a batch that has no erasing deletes, which neither backend nor the test hook produces).

**Timeouts (7): the mutant makes the code never finish, so it is detected by the hang, not missed:** `sageant-mcp` `fit` at `lib.rs:250` (2: the binary search no longer narrows) and `PersistStore::list` at `lib.rs:1101` to `1104` (5: the regrouping loop no longer advances).

## Run 24: forget and purge remove the links made to the chunk (main 6a00168, 0.5.1)

Windows, `-j 2`, `--no-shuffle`, `--all-features`, `cargo mutants --workspace --in-diff <the src and crates changes of 0.5.0, tests excluded>` on `main` 6a00168, **a diff-scoped run, not a full one**. **7 mutants** (the baseline built in 191 s and passed in 132 s): **5 caught, 2 unviable, 0 missed, 0 timeouts**.

Caught (5): `MemoryStore::remove_inbound_links` replaced with `()`, and its two operator mutants at `store.rs:275` (`!=` to `==`) and `:277` (delete `!`); `MemoryStore::purge` replaced with `Ok(())`; `PersistStore::removal_ops` replaced with `Ok(vec![])`. Unviable (2, they do not compile): `MemoryStore::forget` replaced with `Ok(Default::default())` and `PersistStore::removal_ops` replaced with `Ok(vec![Default::default()])`.

Nothing left uncaught or untried in the changed code. A first attempt the same day produced no mutants at all: cargo-mutants refused the diff file because a docs-only change had landed in `exchange.rs` after the diff was made (`Diff content doesn't match source file`), so it was regenerated from the tree under test.

## Run 25: stub verification (X4), 0.5.4

Windows, `-j 2`, `--no-shuffle`, `--all-features`. **First run, a diff-scoped run, not a full one:** `cargo mutants --workspace --in-diff <the .rs changes of the X4 PR>` on the PR's tree (`b9c09d7`, on main `6a00168`): **32 mutants: 21 caught, 8 unviable, 3 missed, 0 timeouts**.

Missed (3, all `src/record.rs:259`, the check in `RemoteLink::decode` that a record under the second header carries `yes` or `failed`, never `no`): replace the match guard `v != Verified::No` with `true`, with `false`, and `!=` with `==`. No test had decoded a second-header record whose mark is `no`.

Unviable (8, they do not compile): `RemoteLink::decode`, `Verified::parse`, `RemoteLink::with_verified`, `RemoteLink::check_fetched`, `RemoteLink::checked_against`, `RemoteLink::verified`, `MemoryStore::verify_remote_link` and `PersistStore::verify_remote_link`, each replaced with a `Default::default()` result.

**Killed** by a new test, `a_second_header_record_must_carry_yes_or_failed` in `tests/remote_verify.rs` (a second-header record with the mark `no` or an unknown word is `Corrupt("verified")`, `failed` is accepted, and a first-header record may not carry a mark). **Rerun on `main` b972c6b** with `cargo mutants --file src/record.rs --re 'RemoteLink::decode'`: **6 mutants: 5 caught, 1 unviable, 0 missed**, the three earlier misses among the caught.

## Run 26: `App::resolve`, the id-prefix lookup (0.5.9)

Windows, `-j 2`, `--no-shuffle`, `--all-features`. **A one-function run, not a full one:** `cargo mutants -p sageant-cli --file crates/sageant-cli/src/app.rs --re 'App::resolve'` on `main` f1e9eae (the baseline built in 65 s and passed in 18 s). **7 mutants: 5 caught, 2 unviable, 0 missed, 0 timeouts** (5 + 2 = 7).

Caught (5): `==` to `!=` at the 64-character full-id test, at the prefix filter and at the new empty-store test (`n == 0`, added in 0.5.9); the deleted `[]` (no match) arm; the deleted `[one]` arm.

Unviable (2, they do not compile): `resolve` returning `Ok(Default::default())`, and `&&` to `||` in the full-id test.

Nothing left uncaught in the function. The empty-store branch from 0.5.9 is killed by `an_unmatched_prefix_names_an_empty_store_and_a_stocked_one_differently`. No new test was needed.

## Run 27: everything changed in `src` since Run 23 (0.4.15 to 0.5.9)

Windows, `-j 1`, `--no-shuffle`, `--all-features`. **A diff-scoped run, not a full one:** `cargo mutants --workspace --in-diff <the .rs changes under src and crates/*/src between main 62c9456 (Run 23) and main f1e9eae (0.5.9)>` (9 files, 36 KB of diff; the baseline built in 74 s and passed in 68 s). **63 mutants: 49 caught, 14 unviable, 0 missed, 0 timeouts** (49 + 14 = 63), in 18 minutes.

Caught, by file: `src/store.rs` 25, `src/record.rs` 8, `crates/sageant-persistant/src/lib.rs` 8, `src/remote.rs` 6, `crates/sageant-cli/src/app.rs` 2. Unviable (they do not compile): `src/store.rs` 5, `src/remote.rs` 5, `crates/sageant-persistant/src/lib.rs` 2, `crates/sageant-cli/src/app.rs` 1, `src/record.rs` 1.

This run re-tests code that Runs 24 to 26 also covered (the forget and purge link removal, `verify_remote_link`, the record decode, `App::resolve`), so it is the check that the tests added since still hold together; the changes to `crates/sageant-trust/src/lib.rs` and `src/lib.rs` produced no mutants. Nothing was left uncaught, so no test was added.
## Run 28: `import` skips ids that carry a tombstone (0.6.0)

Windows, `-j 2`, `--no-shuffle`, `--all-features`. **A diff-scoped run, not a full one:** `cargo mutants -p sageant-cli --in-diff <the change to crates/sageant-cli/src/app/exchange.rs>` on `453263d` (the baseline built in 68 s and passed in 17 s). **3 mutants: 3 caught, 0 unviable, 0 missed, 0 timeouts.**

Caught (3): `import` replaced by `Ok(Default::default())`; the skipped count's `+=` replaced by `-=` and by `*=`. The `if` that tests for a tombstone has no mutant of its own (cargo-mutants does not mutate a condition), so the test `import_keeps_a_forgotten_id_forgotten`, which was seen failing before the change and passing after it, is the check on it. A first attempt with a name filter found 1 mutant (1 caught) and is not counted.

## Run 29: the full-workspace run at the 0.6.0 code

Windows, `-j 2`, `--no-shuffle`, `--all-features`, `cargo mutants --workspace`, **a full run** on tree c109753 (the 0.6.0 code, before the version stamp): **1674 mutants**, took 6 h. **1400 caught, 244 unviable, 23 missed, 7 timeouts** (1400 + 244 + 23 + 7 = 1674). Several `#[cfg(unix)]` tests did not run on this host, so a miss may be killed on Linux CI; that is not claimed.

**Missed (23), by name.** All but one are the same mutants Run 23 listed as not killed, at the line they have now; the reasons are in Run 23 and have not changed:
- `sha256.rs:31:26`, `:38:37`, `:38:27` (`^` to `|` in `compress`); `app.rs:278:39` (delete `!` in `App::open`); `app.rs:639:53` (`&&` to `||` in `search`); `app.rs:705:57` (`/` to `%` in `utc`, the unreachable fallback); `sageant-mcp` `Grants::read_only` to `Default::default()` and `fit` at `lib.rs:249:45` (to `+` and to `/`); `sageant-persistant` `lib.rs:649:45` (the match guard `erased` to `true`).
- Need a condition the tests cannot make here: `add.rs:64:36`, `:75:37`, `:80:31`, `:113:32` (`+=` to `-=` and to `*=` in `walk` and `add`, 8 mutants), `add.rs:104:29` (`+=` to `-=` and to `*=`), `maintain.rs:103:20` (`+=` to `-=` and to `*=`) and `maintain.rs:106:15` (`>` to `<`).
- **Reasoned, not proven** (equivalent: no test can tell the mutant from the original): `sha256.rs:31:26`, `:38:37`, `:38:27` (the `^` terms of `Ch` and `Maj` have disjoint bits, or their OR is the majority, so `|` gives the same word); `app.rs:278:39` (`search` rebuilds a missing index itself); `app.rs:639:53` (the rebuild is idempotent); `app.rs:705:57` (the fallback of `unwrap_or` is unreachable: seconds in a `u64` over 86 400 always fit an `i64`); `Grants::read_only` (the same value as `Grants::default()`); `fit` at `lib.rs:249:45` (a wider search range that no probe reaches, because the whole text is known not to fit).
- **Rerun of `batch_unchecked` (23 December 2026, tree 0f0ec7f1, `-F batch_unchecked`, `-j 1`):** 6 mutants, 6 caught, including the match guard `erased` to `true` and to `false` at `lib.rs:661:45`, which the full run listed as missed.
- **Rerun of `add.rs` and `maintain.rs` (23 December 2026, tree d5de7609, `--file` both, `-j 1`):** 56 mutants, 55 caught (42 in `add.rs`, 13 in `maintain.rs`), 1 unviable (`add.rs:62:5` `real_kind` to `Ok(Default::default())`), 0 missed, 0 timeouts. The line numbers moved with the seam, so this run is not matched mutant by mutant to the 13 the full run listed; it shows none missed in the files.
- Run 23 reported `add.rs:104` `+= to *=` as not reproduced on its rerun; in this run both `-=` and `*=` at that line are missed, so the line has two missed mutants.

**Timeouts (7):** the mutant makes the code never finish, so it is detected by the hang: `sageant-mcp` `fit` at `lib.rs:250` (2) and `PersistStore::list` at `lib.rs:1104` to `1107` (5).

**Change since Run 23:** the population grew from 1628 to 1674 mutants and the missed count fell from 43 to 23, which is the 20 mutants Run 23's new tests killed (43 - 20 = 23). No mutant in `import`, `App::resolve` or the X4 and X5 code is missed.

## Run 30: `put` and `share` after the repeat message, a subset (tree 4beb60dc)

`cargo mutants --in-diff` over the `app.rs` diff of the docs branch (`put` same-text repeat, `share` error) lists 2 mutants, both whole-function replacements (`run` at `app.rs:355` and `put` at `app.rs:533`, each to `Ok(())`); the match arms inside them are not listed separately. Result: 2 tested, 2 caught, 0 missed, 0 unviable, 0 timeouts. Control: `cargo mutants --list` over `sageant-persistant/src/lib.rs` on the same tree lists 337 mutants, so the listing works. This is a subset, not a run of the whole file, and it was taken at 4beb60dc; the commits after it change one string literal and README text, which `cargo-mutants` does not mutate, and the later `hooks_gated` and doctest-position edits are test code and an attribute.

## Run 31: everything changed in `src` since Run 29, per package (tree aeb05134)

`cargo mutants --in-diff` over the `src` diff from the Run 29 tree (c109753, the 0.6.0 code) to aeb05134, `-p sageant-cli -p sageant-persistant`, `--all-features`, `-j 1`, `--no-shuffle`. **24 mutants** (18 in `sageant-cli`, 6 in `sageant-persistant`; `sageant-mcp`, `sageant-lexical`, `sageant-trust` and the root crate list 0). **22 caught, 2 unviable, 0 missed, 0 timeouts** (22 + 2 + 0 + 0 = 24); 14 minutes of testing after a 166 s build and 194 s baseline.

Unviable (2): `add.rs:62:5` `real_kind` to `Ok(Default::default())` and `PersistStore::open_with` to `Ok(Default::default())` (the mutated code does not compile, which is what unviable means).

Control: `cargo mutants --list` over all of `add.rs` finds 43 mutants, so the list query works. A bare `--in-diff` without `-p` looks only at the root crate and reports "No mutants to filter"; that was not a result, which is why this run names its packages. The tests added after this tree (the CLI claim pins) are not mutated here: they add test code only.
