# Design note: cross-graph link addressing (ROADMAP X4, docs only)

Status: **proposal; nothing built, no code until pm-ants says so.** Task `sageant-X4-survey` from pm-ants, 2026-12-15. Approved in
principle by CireSnave 2026-11-18 ("Cross-graph addressing, sharing, replication, and transport are covered by my approval"); the
choices below are the lane's recommendations and go to pm-ants as `[ASK]`s. Facts about code are from `origin/main` fc692ce (0.4.2).
Prior art, with what was and was not verified: `SURVEY-CROSS-GRAPH-ADDRESSING.md`.

Rules this rests on (all already decided, not reopened): entries start private; writing to a shared collection needs the existing
per-collection grant, and **no new privacy guard** (CireSnave 2026-11-18); `forget` and `purge` act on this store only and nothing
propagates (decided point 2); "a remote rating is a claim, not trust"; stubs are **untrusted text, origin-labelled data**; no network
in the core; no float in storage; a home written by an older sageant opens unchanged.

## 1. The address

An **address** names one thing in one graph:

```
Address { graph: GraphId, chunk: ChunkId, pin: Option<Pin> }
Pin     { version: u32, hash_alg: "sha-256", content_hash: <hex>, }
```

- **`graph`** is needed because `ChunkId` is not unique across graphs (survey s2). It is an opaque identity, **never a location and
  never a name that can be re-assigned** (AT Protocol: "AT URIs referencing handles are not durable"; RFC 6920: the authority proves
  nothing).
- **`pin: None` is a floating reference** to the lineage ("the latest"); **`pin: Some` is a strong reference** to one immutable
  version, checkable by its hash. This is the AT Protocol / Nostr split (URI-only versus URI plus hash; `a` versus `e`).
- **The hash algorithm is a field, always** (git's transition; RFC 6920; CID). Only `sha-256` is accepted in v1; any other name
  is stored but treated as **unverifiable**, never as matching.
- **Canonical form:** an address whose `graph` is this store's own graph id is the local chunk, stored as an ordinary local link. A
  remote link is only ever to another graph, so one target has one spelling.
- **Text form** (for the CLI, export and the MCP envelope), proposed: `sageant:1:<graph>/<chunk>[@<version>:sha-256:<hash>]`, lowercase hex
  for ids and hashes, URL-safe, with a leading scheme version (CID: "Upgradability"; Matrix v4: the `/` lesson). Opaque to clients.

**GraphId (Q1).** Options: (a) a random 256-bit id minted once per store and kept in the store; (b) the hash of a public key, so the
identity is self-certifying (SSB feed id, DID). Recommend **(a) now, in a scheme-versioned text form that can later name a key-derived
id**, because (b) needs key custody and signing, which are X5/X7 questions, and X4 involves no network. Cost of (a): until X5/X7, nothing
proves a graph is who an address says; that is the same position as any unsigned name (RFC 6920 s10) and the design must say so
(section 5). A graph that is copied or restored keeps its id, which is correct for a restore and a hazard for a fork (two live graphs,
one id); `sageant` will refuse to import a store's id into a different home without `--new-graph-id`.

## 2. The link and where it lives

A remote link is a new record kind, **not** a change to `l/` and `r/`:

- `x/<from>/<kind>/<graph>/<chunk>` holds the link's remote half (pin, stub, hints, `created_at`, `from_version`); `y/<graph>/<chunk>/<kind>/<from>`
  is the reverse entry (who here points at that remote chunk), written in the same atomic batch.
- Old builds ignore keys they do not know, so reads keep working. **Hazard:** an old build's `forget` would not remove `x/` records
  (they hold a stub of another graph's text), and a build that predates any marker cannot check one. So this ships in two releases
  (Q5): first a release that writes and checks a **store-format marker** (`m/format`) and refuses to write to a store whose marker it
  does not know; only a later release may write `x/` records. A build older than the first release remains a hazard; the README says so,
  and the first release must say it in its CHANGELOG. `removal_ops` removes a forgotten chunk's own `x/` and `y/` records by prefix.
- **Allowed kinds (Q3):** `cites`, `related`, `corroborated-by`, `contradicted-by`. **Refused:** `part-of` and `derived-from`, because the
  cycle check (CONTRACT D7) cannot see another graph, so it could not keep the promise it makes locally, and the decay maintainer's
  dependency rule (X2) reads those links locally.
- **No effect on derived state until resolved and mapped:** a remote link does not feed `derive_confidence`, `worth-v1` (a new worth
  model id would be needed to count one) or `maintain`. Evidence from another graph enters trust only through the X3 mapper
  (`sageant-trust`, `import_rating`), with the remote as its own source, never as a level.
- Writing one needs the same per-collection write grant as any link. The MCP server does not get a tool for it in this row (Q7).

## 3. The stub

A stub is **the linker's copy of claims about the target**, kept so the link is useful unfetched (the citation shape of the proposal):

```
Stub { label: ≤120 bytes, snippet: ≤400 bytes, remote_origin: Origin, remote_kind: string,
       seen_version: u32, seen_hash: <pin-shaped>, seen_at: Timestamp, verified: Verified }
```

- **Every field is a claim by the remote** (Web Annotation: hints "are not to be considered authoritative"). It is stored as NFC text,
  **passed through the secret screen like any write** (a stub can carry a secret), size-capped, and never merged into chunk content.
- **`verified`** is `No` by default. It becomes `Yes` only when someone has fetched the target version and (1) the SHA-256 of its
  content equals the pin's `content_hash`, and (2) the snippet is a substring of that content. It then says "this text really was
  in a chunk with this hash at fetch time". It does **not** say the graph is who the address claims (section 5).
- A stub is **not refreshed by sageant** (no network). A host that fetches calls a new store method with the fetched version; a
  mismatch records `verified: Failed` and keeps the old stub marked stale, never silently replacing it.
- The MCP envelope (when X4 code exists) shows a stub in its own field labelled untrusted, as chunk content already is; `content`
  is never altered. Chunk-level `origin` for a stub is the remote's reported origin class prefixed as remote, so it cannot pass for
  a local `User`.

## 4. Hazards (from the specs read; none tested)

1. **Stub as prompt injection.** Same defence as chunk text: origin label, field boundaries, size caps, secret screen, no markup.
   A thousand stubs must not break the response budget: cap remote links per chunk (proposed 64) and keep the existing response limits.
2. **Location hints are advisory.** `hints: Vec<String>` (≤8, ≤200 bytes each) are stored as text and **never fetched by sageant**;
   the resolver belongs to the host. ActivityPub and Nostr treat them as optional; neither says how to distrust them.
3. **Identity versus location.** Never derive the graph id from a hint; never accept a hint as proof (RFC 6920 s10).
4. **Hash agility.** Unknown algorithm: unverifiable, never "equal". Truncated hashes are different names from full ones (RFC 6920 s10), so a
   truncation is refused in a pin.
5. **Stale and removed.** A remote forget cannot propagate (decided). The stub is then a local copy of text the origin removed; the README
   must say so, and `sageant` offers `unlink` to delete a remote link with its stub.
6. **Spoofed graph.** Until X5/X7 sign or authenticate, anyone can claim a graph id. `verified: Yes` is about bytes, not about the name.
7. **Resource limits** when a resolver fetches (recursion, redirects, private addresses, URI schemes) are the host's and X7's; X4 provides
   no fetch path to attack.

## 5. What this does and does not give

Gives: a stable, URL-safe address that survives renames and moves; strong and floating references; a hash that is checkable without
trusting the source's name; stubs that are labelled, capped and screened; no change to existing keys. Does **not** give: knowing a graph
is who it says (X5/X7); fetching (no network); propagation of deletes; any change to trust levels (X3 defaults); or sharing semantics (X5).

## 6. Decisions (`[ASK]` to pm-ants; recommendations first)

| Q | Question | Recommend |
|---|---|---|
| Q1 | GraphId: random per store, or key-derived? | random 256-bit now, scheme-versioned text form that can later carry a key-derived id |
| Q2 | Default reference: pinned or floating? | **pinned**; floating only when asked; both stored |
| Q3 | Remote link kinds | `cites`, `related`, `corroborated-by`, `contradicted-by`; refuse `part-of`, `derived-from` |
| Q4 | Stub fields and caps | label 120, snippet 400, hints 8x200, 64 remote links per chunk (numbers are proposals) |
| Q5 | Where stored, and old builds | new prefixes `x/` and `y/`; a marker-checking release first, `x/` records only in a later one (a build older than the marker cannot be stopped) |
| Q6 | Allow a reference with no hash at all? | yes (floating), shown as unverifiable, never as verified |
| Q7 | mcpant HOLD (pm-platform): no PR to mcpant, keep sageant-mcp's untrusted-text envelope, response budget and grant wording stable | no MCP change in X4; a later row adds the stub field after pm-platform agrees |
| Q8 | Export and import | export carries remote links as a new record type; an older importer must refuse the file, not skip the records |

## 7. Tests when built (red first, each with a sabotage)

An address round-trips through text with the version prefix and rejects any other scheme version; two graphs holding equal text under
equal collection names give equal `ChunkId`s and still different addresses; an own-graph address is stored as a local link; a remote link
to `part-of` or `derived-from` is refused; unknown hash algorithm is never `verified`; a truncated hash is refused; a mismatching
fetched hash records `Failed` and keeps the stale stub; a snippet not in the content is not verified; the secret screen runs on a stub
and the refusal is audited without the text; `forget` removes `x/` and `y/` records and a file scan finds neither the stub text nor the
remote chunk id (positive control: found before); a marker-aware build refuses to write to a store whose marker it does not know, and no `x/` record is written by a build before that check exists; a remote link
changes no `derive_confidence`, `worth_of` or `maintain` result; the response stays under the existing budget with 64 stubs.

Order if approved: address type and text form, then the format marker alone (own release), then the `x/`/`y/` records, then stub verification, then
`unlink`, then export/import, then the envelope field. X5 (sharing) and X7 (transport) build on it; neither is started here.
