# Prior-art survey: addressing an item in another graph (ROADMAP X4)

Date: 2026-12-15; run by: lane `sageant`, Claude Sonnet 5.5, on pm-ants' task `sageant-X4-survey`. **Not legal advice.**

**Method.** Nine public specifications were fetched on 2026-12-15 by read-only fetch agents (Sonnet), each told to return short
verbatim quotes with section numbers and to say what it could not read. Nothing was copied beyond short quotes; no code was read.
**What "verified" means here:** a quote below was returned from the page text. Several pages came back only in part (the tail of a long
page is a model-made summary, not page text); those claims are marked **[S]** and must be re-read before anything relies on them.
Where a thing I expected was not on the pages read, that is said, not filled in from memory. The repositories `ROADMAP.md` excludes
(`eidetic-engine`, `cyberbrain-core`, `velesdb-memory`) were not read, and no ISO/IEC or licence-restricted publication was read.

The question (ROADMAP X4, proposal section 3): a link in one graph names a chunk in **another** graph, with a **stub** (enough of the
target to be useful unfetched). What makes such a reference stable, checkable and safe?

## 1. Findings, by what each system teaches

| System (page read) | What it does | Lesson for X4 |
|---|---|---|
| **RFC 6920** `ni:` names | `ni://[authority]/alg;val`; "The sha-256 algorithm ... is mandatory to implement" (s2); a truncated hash "MUST indicate this" in the name (s2); a truncated and a full name are different names (s10) | **Put the hash algorithm in the name.** A pin without an algorithm cannot survive a hash change. The authority is only a hint: "Application developers MUST NOT assume any relationship between the registrant of the domain name ... and some matching content" (s10). The RFC says nothing about versions or mutable objects |
| | "name-data integrity": the proof "is only as good as the proof of integrity for the name from which we started" (s10, paraphrased closely; read in full) | a verified hash proves the bytes match the name, not that the name came from who you think |
| **Multiformats CID** (repo archived 2026-06-30; the maintained spec at specs.ipfs.tech/cid was **not** read) | a CIDv1 is `<version><content-type codec><multihash>`; "a typed content address: a tuple of (content-type, content-address)"; goals "Avoid Lock-in" and "Upgradability: CIDs encode a version" | version the identifier format itself, and name the hash function inside it. Nothing read says how a CID relates to mutable data |
| **AT Protocol** (`at://`, data model, DID) | "AT URIs are not content-addressed, so the contents of the record they refer to may also change over time"; "When a strong reference to another record is required, best practice is to use a CID hash in addition to the AT URI"; the authority "does not indicate a network location"; "AT URIs referencing handles are not durable"; best practice is a DID, not a handle, across repos | **the same split X4 needs: a floating reference (who/what) and a pinned one (URI plus content hash).** Identity must not be a location or a rename-able name. (The term `strongRef` itself was not found on the Lexicon page; the prose on the URI page says the same thing) |
| **Nostr** NIP-01, 10, 19 | event id = "sha256 [of] the serialized event"; replaceable and addressable events are named by `kind:pubkey:d-tag` and "only the latest event MUST be stored"; an `e` tag names one event by hash, an `a` tag names the latest of a slot; both carry an optional "recommended relay URL"; NIP-19 relay hints say where an entity is "more likely to be found" | **two reference forms exist in one protocol: pinned (`e`) and latest (`a`).** Location hints are optional and advisory. The three NIPs say nothing about verifying or distrusting a hint |
| **DataCite** relation types (Zenodo help pages) | `HasVersion` / `IsVersionOf`, `IsNewVersionOf` / `IsPreviousVersionOf`; Zenodo: a new version "is a completely new record with separate metadata, files and persistent identifier", linked to the others so a citer "can be sure the files did not change" | the lineage-versus-version split is normal scholarly practice. **Not found on the pages read: the "concept DOI" / "version DOI" wording** I expected; do not cite it |
| **W3C Web Annotation** | "The Target ... may be more specific than the entity identified by the resource's IRI alone"; hints about a target "are not to be considered authoritative information", and if the external resource contradicts them "the external resource is authoritative" (3.2.1 note); `TextQuoteSelector` (`exact`, `prefix`, `suffix`) and `State` re-find the right text after a change **[S]** | **a stub is a hint, never the authority.** A quote with context is a cheap way to say "this is the passage I meant" that survives edits, and can be checked against the fetched text |
| **Memento (RFC 7089)** | an Original Resource has Mementos, each its own URI; a Memento "constitutes a promise that the resource state ... will no longer change"; but a Memento "may very well not be byte-to-byte the same" as what the original returned (s3.1) | an archived copy is a statement by the archive, not the original. A content hash is the check Memento lacks. A past state needs its own stable name |
| **ActivityPub** | ids are dereferenceable HTTPS URIs "with their authority belonging to that of their originating server"; "Servers SHOULD validate the content they receive to avoid content spoofing attacks"; the minimum check is "that the object appears as received at its origin"; "No particular mechanism for verification is authoritatively specified"; limits on recursion and indirection (summary **[S]**) | a received claim should be checked at its source, or by signature, or not trusted. Dereferencing a remote id is where fetch-safety rules (recursion limits, localhost, URI schemes) arise; the page's SSRF wording was not confirmed |
| **Secure Scuttlebutt** | a feed id is an Ed25519 public key ("This is why the identity is also called a feed ID"); each message links to the previous one in an "append-only log"; a message id is a hash of the signed message and blobs are re-checked against their sha256 **[S]** | a self-certifying identity (the key is the name) needs no registry; cost: key loss means a new identity ("they will need to generate a new identity") |
| **Matrix** room v3 and v4 | event id = "the reference hash of the event" with a `$` prefix; "Clients should be treating event IDs as opaque identifiers"; v4 changed the encoding because v3's standard base64 ids contained `/` (reverse proxies, URLs) | a text form of an id must be URL-safe from the start; treat ids as opaque |
| **git** hash-function transition | "At its core, the Git version control system is a content addressable filesystem"; moving hash "affects both object names and object content"; the signed payload "does not explicitly name the hash used"; a compat mapping lets both names work but costs lookups, forbids some features, and has a long tail | **the price of an unnamed hash.** Every identifier that carries a hash must also carry which hash, from the first version of the format |

## 2. What this means for sageant (read from the code at `origin/main` fc692ce, not from the survey)

- `ChunkId` is `SHA-256(collection, 0x00, content hash of the first version)` (`src/model.rs`). It is **not unique across graphs**: two
  graphs holding the same first text in a collection of the same name derive the same id with different histories. It also does not
  commit to later versions. So an id alone cannot name a remote chunk; a **graph identity** is required.
- A `Link` holds `from`, `from_version`, `kind`, `to` (a local `ChunkId`) and `created_at`; stored as `l/<from>/<kind>/<to>` and
  `r/<to>/<kind>/<from>` (`crates/sageant-persistant/src/lib.rs`). A remote target cannot be one of those without changing both keys.
- The content hash is already a stored field, SHA-256 of NFC UTF-8 (CONTRACT D2): a pin needs no new hashing.

## 3. What the survey does not cover

- **Not read:** the maintained CID spec; the Lexicon `strongRef` text; the Matrix reference-hash algorithm (server-server API); the
  tails of the Web Annotation Model, RFC 7089, ActivityPub (appendix B) and the SSB guide; DID method specifications; Xanadu-style
  transclusion; the Software Heritage identifier standard (now an ISO publication, so excluded by the portfolio rule); distributed
  hash-table literature (belongs to X6).
- **Not a security review.** Section 4 of the design note lists hazards from the specs read; none was tested.
- Quotes are short and attributed. No page was copied.
