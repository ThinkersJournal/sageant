# sageant

A durable knowledge store for people and AI agents. You put text in; it keeps every version, remembers where it came
from, finds it again with search, and lets you hide it (archive), make it unretrievable (forget) or remove it for good
(purge). An AI client can read it, and write to the collections you allow, over MCP.

## Status

Pre-1.0: the API is unstable (a breaking change moves the second version number).

## Install and first run

```
cargo install sageant-cli
```

That puts a `sageant` program on your path. There is no setup step; the first command creates the store.

```
sageant put "Owls hunt at night and see well in the dark"     # prints the new chunk's full 64-character id, and says `stored in notes (version 1)`
sageant search owls                                           # one line per hit: score, id, a snippet (higher scores match better; compare them within one search only)
sageant get 0a02                                              # an id prefix is enough if it is unique
sageant add ~/notes                                           # put a folder of .txt and .md files (never reads outside it)
sageant list
sageant where                                                 # where the store lives
```

A chunk is one stored note; a collection is a named group of chunks (`notes` unless you say otherwise); a kind is the label a chunk carries (`note` unless you say otherwise).

The store is two SQLite files in your user data directory (`%LOCALAPPDATA%\sageant` on Windows,
`~/Library/Application Support/sageant` on macOS, `$XDG_DATA_HOME/sageant` or `~/.local/share/sageant` elsewhere).
Set `SAGEANT_HOME` or pass `--home <DIR>` to keep it somewhere else.

Other commands: `trust <id>` (the level a chunk has earned and why; `--save` keeps it, `get` then shows it), `history`, `links`, `link <from> <kind> <to>` (the kind is spelled exactly `PartOf`, `DerivedFrom`, `Cites`, `Related`, `CorroboratedBy` or `ContradictedBy`; `related` is refused: write `Related`), `archive <id>`, `unarchive <id>`, `forget <id> [--reason <why>]`, `purge`, `export`, `import`, `reindex`, `info` (which storage backend PersistAnt chose, and why), `serve`. `link`, `archive` and `unarchive` print nothing when they work; the exit status says so. `forget` prints one line. On a `sqlite-secure` store: `forgotten: <id> is erased from the store files (its bytes were zeroed as they were freed). Copies your file system, snapshots or backups keep are not touched.` On any other backend: ``forgotten: <id> is now unretrievable, not erased: its stored copy was overwritten where the database allows it, but this database can leave stale fragments of it in the file. `sageant export`, then `sageant import` into a new home gives you a store that zeroes freed bytes.``; after it, `get <id>` fails with "that chunk was forgotten" until the same text is put again, and then `get <id>` shows the new chunk (the tombstone no longer answers for that id). `cargo install sageant-cli` builds from source and takes several minutes (about seven on one Windows machine).

Back up with `sageant export --out backup.jsonl`; restore (or move to another machine) with `sageant import backup.jsonl`,
which is safe to repeat. A store with shares (see below) exports them too, as export version 2; a sageant that only knows version 1 refuses such a file whole, since it cannot represent the shares, and a store without shares still writes version 1. From 0.6.0, `import` leaves a forgotten id forgotten: a chunk with a tombstone in the store is skipped and counted as skipped, whatever the file holds. `import` prints one line on stderr, `imported N chunks (M versions), K links; skipped S already present or not applicable`; a second run of the same file stores nothing and prints a larger `skipped`. From 0.5.0, forgetting a chunk removes the links other chunks made to it, so an export made afterwards has none for that chunk; links made to a chunk forgotten under 0.4 or earlier are still in the store and in its export, and import skips a link whose target is not there. `sageant --help` lists
them all.

## Removing things

- **archive** keeps a chunk but takes it out of search and listings (`sageant list --all` shows it).
- **forget** removes a chunk's content and its own links and leaves a minimal tombstone. From 0.5.0, links other chunks made to it go with it, so `sageant links` on those chunks no longer lists them; a chunk forgotten under 0.4 or earlier keeps the links made to it before the upgrade (`docs/UPGRADING.md`). The tombstone keeps the chunk's id, so an id you have already given out still answers "forgotten"; sageant does not promise the id reveals nothing. `sageant info` says how your backend gets rid of
  the bytes, and this table is the single source for what each means (the other docs link here rather than restate it):

  | Backend (PersistAnt id) | Who has it | What `forget` does | Checked by |
  |---|---|---|---|
  | `sqlite-secure` | a new store | **erased from the store files** in one atomic step: freed bytes are zeroed, for the chunk's text and its search terms | tests that read every database file back after a forget (`crates/sageant-persistant/tests/erase.rs`, and a forget through a real MCP session in the CLI tests) |
  | `sqlite`, `sqlite-full` (WAL) | an older store, or one you name | **unretrievable, not erased**. The forget is one atomic batch that also asks the storage layer (PersistAnt) to overwrite the stored copy, which clears the text of a few chunks, but SQLite can leave stale fragments of a record in pages it split or rebalanced earlier, and forgetting eight or thirty chunks measurably leaves copies of some of them (PersistAnt does not claim an erasing delete for these backends, for the same reason) | tests that read the files back at 1, 3, 8 and 30 chunks: zero left at 1 and 3, copies left at 8 and 30 (a test pins this, so if it ever stops being true the table is re-measured before it changes); with the overwrite switched off the text is left even at 3 (the control) |
  | any other backend that qualifies | only if you name it | **unretrievable only**: the freed bytes may stay in the file | not claimed |
  | `memory`, `fs` | cannot be used: PersistAnt records no atomic batches for them | n/a | n/a |

  Only `sqlite-secure` is claimed to erase, and that is checked at up to thirty chunks. None of them reaches copies your file system, snapshots, backups or an SSD's wear levelling keep.
- **purge** removes everything about a chunk, tombstone included. It needs you at a terminal to type a confirmation,
  and no MCP tool can do it.

A note on what is shared: `forget` and `purge` act on this store only. Anything you have exported, copied or published outside it should be assumed to stay known: what has been communicated cannot be stopped from circulating, and sageant does not try to engineer around that. Data leave a store only through `export`, the commands that print it and the MCP tools you grant. (`sageant share` only lists a chunk in another collection of the same store; it sends nothing out.)

After a `forget`, `sageant get <id>` and `sageant history <id>` answer "that chunk was forgotten (it is unretrievable)", and `list` and `search` no longer show it: the tombstone is what makes
that answer possible, and it holds no text. `forget` makes the chunk unretrievable; putting the same text again stores it again as a new chunk under the same id (a chunk's id comes from its text and its collection, so the same text in the same collection always has the same id): version 1, with none of the old history, links or trust.

## Keeping within a budget

Nothing is automatic until you say how big a collection may be, and nothing is lost when it shrinks: `maintain` only archives, and `unarchive` brings a chunk back.

```sh
sageant budget notes 1000000     # bytes of active text; `sageant budget` lists, `--clear` removes
sageant pin <id>                 # never archived by maintain; pins hold at most half the budget
sageant maintain --dry-run       # what it would archive
sageant maintain
```

A collection over 75% of its budget is brought down to 65%: the chunks with the lowest worth go first (worth is a number sageant works out from a chunk's links, age and revisions: few links, old, seldom revised), the oldest first among equals. A chunk that an active chunk is `PartOf` or `DerivedFrom` stays (if B is `PartOf` A and B is active, A stays, so a whole is never archived out from under its parts). Pins and budgets are set only by you at the command line: an AI client over MCP cannot read or change them. They are not in `export`, so set them again after an `import`. `maintain` runs when you run it; nothing runs it in the background.

## Links to other graphs (library only for now)

A chunk can link to a chunk in a different store, named by an address: `sageant:1:<graph id>/<chunk id>`, optionally pinned to a version and a content hash (`@<version>:sha-256:<hash>`). Only the library (`PersistStore::link_remote`) makes them: there is no CLI command or MCP tool for them yet. `export` and `import` carry them (export version 2, with the stub); a remote link is restored on its source chunk's current version, and one whose source is not in the store, or whose address is this store's own, is skipped and counted.

- Four kinds may cross graphs: `Cites`, `Related`, `CorroboratedBy` and `ContradictedBy`. `PartOf` and `DerivedFrom` are refused, since they say a chunk is made of or built from another one in the same store.
- A link may carry a stub: a short label and snippet copied from the other graph. It is that graph's claim, not a fact: it is screened for secrets, capped at 120 and 400 bytes, and never checked against the target. A pin is checked only for `sha-256` (other algorithms read as unverifiable).
- A chunk holds at most 64 remote links. `forget` and `purge` remove a chunk's remote links and stubs from this store and nothing elsewhere.
- The first remote link raises the store's format marker (a number kept in the store that says which sageant features have written to it) to 2. No sageant command shows or lowers the marker. A build older than 0.4.5 does not check the marker, so keep it away from a store that has remote links.

## Sharing by reference

`sageant share <id> <collection>` lists a chunk in another collection too, without copying it: the chunk stays one object in its home collection, and `sageant list --collection <collection>` shows it there, marked `[shared from <home>]`. By default the listing follows the chunk's newest version; `--pin N` shows version N only. `sageant unshare <id> <collection>` takes it out again. The target collection must already hold something (a share never creates a collection), a chunk cannot be shared into its own collection, and `forget` and `purge` remove its shares with it. **Sharing is membership, not visibility:** every client can read everything already (the write grants only gate writing), so a share changes where a chunk is listed and nothing about who can see it (reads are never limited by collection; only writes are). The first share raises the store's format marker to 2, as the first remote link does, and a sageant build refuses to write to a store whose marker is higher than any it knows (it can still read it); `sageant search <words> --collection <collection>` also finds chunks shared into that collection (marked the same way); there is no MCP tool for shares.

## Use it from an AI client (MCP)

`sageant serve` speaks MCP on standard input and output. It is read-only unless you name collections the client may
write to:

```json
{ "mcpServers": { "sageant": { "command": "sageant", "args": ["serve", "--allow-write", "notes"] } } }
```

The client gets ten tools (`sageant_get`, `_list`, `_search`, `_links`, `_history`, `_put`, `_supersede`, `_link`,
`_archive`, `_forget`) and no purge. Everything it reads comes back in a JSON envelope; the stored text is only ever in
the `content` field, as data. What a client writes is marked as written by an agent, never by you.

## The crates

| Crate | What it is |
|---|---|
| `sageant` | The model and rules: chunks, versions, links, confidence, deletion, an in-memory store |
| `sageant-lexical` | BM25 search with integer-only scoring, behind a `TextIndex` trait |
| `sageant-trust` | maps a claim and its links onto EpistemologicAnt's evidence graph, refusing evidence with no source, a removed source or a source contradicting itself and derives a level (`low` to `well-corroborated`, or `unrated`) with its reasons; the library can store that as a snapshot per chunk version (removed by `forget` and `purge`, not in `export`); the CLI shows it with `sageant trust <id>`, and this crate has no display code of its own |
| `sageant-persistant` | A durable store and text index on PersistAnt key-value backends (SQLite) |
| `sageant-mcp` | The MCP server |
| `sageant-cli` | The `sageant` command |

`docs/CONTRACT.md` is the design; `docs/MUTATION.md` records the mutation testing.

Licensed under either of the Apache License, Version 2.0 (`LICENSE-APACHE`) or the MIT licence (`LICENSE-MIT`), at your
option.
