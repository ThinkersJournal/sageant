# Design note: sharing by reference (ROADMAP X5, docs only)

Status: **approved as recommended by pm-ants 2026-12-16 (Q1 to Q5; read scoping is out, CireSnave 2026-11-18: no extra privacy guard). Built in slices:** core and `MemoryStore` shares, the persistent store (`s/` and `z/`), the CLI `share`, `unshare` and the `list --collection` marks. **Also:** CLI `search --collection` follows shares. **Sharing is membership, not visibility.** Original text: The row reads: "Sharing: a chunk version referenced from a shared
collection, so the existing per-collection grants apply. No new per-entry grant scope, no new privacy guard" (approved 2026-11-18).
Prior art and its gaps: `SURVEY-SHARING.md`. Facts about code are from `origin/main` 17b7f17.

Rules this rests on (decided, not reopened): entries start private; writing to a collection needs the existing per-collection write
grant and **nothing new** (CireSnave 2026-11-18); `forget` and `purge` act on this store only and nothing propagates; a remote claim is
untrusted text; no network in the core; a home written by an older sageant opens unchanged.

## 0. What exists today, and the question it raises

Today `Grants` holds **write** permission per collection and nothing else: "Reads are always allowed". A chunk lives in exactly one
collection, set at `put`. So with no read scoping, "sharing" cannot mean "let another client see this", because every client
already can. **This note therefore treats X5 as membership, not visibility** (Q1 below asks whether that is what was meant).

## 1. The reference

```
Share { collection: String, chunk: ChunkId, pin: Option<u32> }     // pin = a version, or None = the lineage's head
```

- A **share** puts a chunk lineage into another collection's listing **without copying it** and without changing the chunk's home
  collection, id or hash. The chunk is still one object (survey 4: a list refers to items, it does not contain them).
- **`pin: Some(v)`** shows version `v` forever; **`None`** shows whatever the head is. Local chunks are immutable per version, so a pin
  is checkable against the stored version and needs no hash here (a remote pin would, and is X4's `Pin`).
- **Writing a share needs the write grant on the target collection and nothing else.** It reveals nothing a client could not already
  read, so no new guard is needed (that is the point of Q1).
- **Capability only narrows (survey 2):** a share can never give a client more than reading, so it adds no write path to the home
  collection; changing the chunk still needs the grant on its home collection.

## 2. Storage

A new prefix `s/<collection>/<chunk id>` with value `{pin, at, actor}`, and a reverse `z/<chunk id>/<collection>` so `forget` finds
the memberships in one scan (the same shape as `l/` and `r/`). Both are derived-free, small and contain no content. Recording a share
is audited (it changes what a listing shows) with action `Share` and the collection, never the content. The store-format marker rises
to the next number on the first share, because an older build would not remove them on `forget` (the 0.4.5 rule).

## 3. Reading

`list --collection C` returns chunks homed in `C` **plus** chunks shared into `C`, each marked `shared from <home>` so a client can see
which is which. Search follows the same rule. A shared item is **never** copied into `C`'s text index: it is found through its home
entry, so forgetting it needs no index surgery.

## 4. Removal (survey 6 and 7: erasure is a request)

- `forget` / `purge` of a chunk deletes its shares (both keys) in the same atomic batch, overwriting like content. A share of a removed
  chunk never lists as present.
- Removing a **share** (new `unshare`) leaves the chunk untouched and is audited.
- Nothing propagates to other stores (decided). A store that exported a share keeps what it exported; the README's "what has been
  communicated cannot be taken back" line already says so.

## 5. Hazards

- **A shared chunk's text is the home owner's text:** secret screening already ran at `put`, so a share adds no new input to screen.
- **A share must not launder trust:** a chunk's `origin` and `source` stay those of its home entry; a listing in `C` never implies
  `C`'s writers vouch for it.
- **Name reuse:** collections are strings; renaming does not exist, so a share cannot silently re-point. (Add a rule if renaming ever
  does.)

## 6. Decisions (`[ASK]` to pm-ants; recommendations first)

- **Q1.** Is X5 membership only (this note), or does it also add read scoping (a client sees only collections it is granted)?
  Recommend **membership only**: read scoping is a privacy-model change the row forbids ("no new privacy guard"); it needs CireSnave.
- **Q2.** Pin or float by default? Recommend **float** (`None`) with an explicit pin option, the reverse of X4, because a local share
  of your own chunk should follow your edits.
- **Q3.** May a share target a collection that does not exist yet? Recommend **no**: refuse with `NotFound`, so a typo cannot create
  a listing.
- **Q4.** Should `unshare` need only the target's write grant? Recommend **yes**.
- **Q5.** MCP: sharing tools would be new surface. Recommend **none in X5**, as for X4 (mcpant hold); CLI and library first.

## 7. Tests when built (red first, each with a sabotage)

A share lists in the target and not in other collections; a pinned share keeps showing its version after a supersede while a floating
one follows the head; `forget` and `purge` remove both keys and no share of a removed chunk lists (read every database file back, with
a positive control); a refused share (unknown collection, unknown chunk, no grant at the CLI/MCP layer) changes nothing; `unshare`
leaves the chunk and its other shares; the marker rises only on the first share; an older marker value is refused; a corrupt record
is named; the audit entry holds the collection and never content.
