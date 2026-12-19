# Proposal: what `sageant-mcp` could show of remote links, stubs, verification, trust and shares

Status: **a proposal, nothing is built, and nothing here is agreed.** Written 2026-12-17 by the `sageant` lane for `pm-platform`'s
reading. It touches `sageant-mcp`'s envelope, which is under the mcpant hold (no `sageant-mcp` behaviour change and no mcpant PR until
`pm-platform` agrees), so this is words only: no code accompanies it. Read at `sageant` 0.5.5.

## 1. What the MCP tools show today

Ten tools, no purge: `sageant_get`, `_list`, `_search`, `_links`, `_history`, `_put`, `_supersede`, `_link`, `_archive`, `_forget`. A chunk is
served in a fixed JSON envelope (`id`, `version`, `collection`, `kind`, `origin`, `confidence`, `status`, `source`, `created_at`, and
`content` as one JSON string with `truncated` and `content_bytes`). The stored text is never prose, never in another field and never in an
error. `sageant_links` returns `{"from": [...], "to": [...]}` with local links only (`from`, `from_version`, `kind`, `to`, `created_at`).
Writes need a per-collection grant; a client writes as `Origin::Agent`.

What the library has and the tools do not show: **remote links** (a link to a chunk in another graph, with an optional stub and, since
0.5.4, a `verified` mark), **trust levels** (`sageant-trust`), and **shares** (a chunk listed in a second collection).

## 2. The rule any new field must keep

A remote link's stub (`label`, up to 120 bytes, and `snippet`, up to 400) is **text another graph wrote**. It is as untrusted as chunk
content, so it follows the same rule: it appears only as a JSON string value in a fixed field, never in prose, never in an error, never
followed. A link's target address (`graph`, `chunk`, optional `pin`) is an identifier, not instructions. The server never fetches a remote
target on its own, so it never says a remote chunk's content is what a stub claims: `verified` is only ever the store's record that a
**host** checked a fetched copy (`yes` or `failed`; `no` means no check has been made).

## 3. Proposed additions, smallest first

Every one is **additive** (new fields or new tools; no existing field changes), read-only, and uses what the library already returns.

1. **`sageant_links`: add `"remote": [...]`.** For a chunk id, its remote links, each
   `{"kind", "graph", "chunk", "pinned": bool, "stub": {"label", "snippet"} or null, "verified": "no"|"yes"|"failed", "created_at"}`.
   Absent today, so a client written against the present shape ignores it. The same 64-links-per-chunk cap bounds the response, and the
   token budget cut is reported as for every list. Remote links *to* a local chunk from another graph do not exist in this store (the
   reverse key is for a local lookup of who points at a remote target); do not offer them.
2. **A read-only `sageant_trust` tool** (or fold into `sageant_get` behind an argument): `{"level": "<name>", "reasons": [...],
   "independent_supporters": n}` for one chunk, from `sageant-trust` over the same store. Needs `sageant-trust` as a dependency of
   `sageant-mcp` (it depends on `epistemologicant-record`), which is a weight and a coupling question for `pm-platform`; the alternative
   is to leave trust to the CLI. A level is a derived opinion, not stored text, and its `reasons` are fixed phrases.
3. **`sageant_get`: add `"shared_into": [collection, ...]`** and let `sageant_list` for a collection include a chunk shared into it
   with `"shared_from": "<home collection>"`, as the CLI marks it. Shares change what a collection *contains*, so the grant rule needs a
   sentence: a read of a collection shows its shares; a write grant on a collection does **not** grant writing the home chunk.
4. **No write tools for any of this.** `link_remote`, `verify_remote_link`, `share` and `unshare` stay library and CLI only. A verify
   needs fetched content, which the MCP server must not obtain on its own (the injection rule above), and an agent that could mark a
   link `yes` would make the mark worthless as evidence.

## 4. Questions for `pm-platform`

- Is a field added to `sageant_links` acceptable under the hold, or do you want a new tool instead (safer for clients that reject
  unknown fields)?
- Does mcpant or another host treat `sageant-mcp`'s envelope as a contract you test against (so any field is a coordinated change)?
- Is pulling `sageant-trust` and `epistemologicant-record` into the MCP server's dependencies wanted, or should trust stay out of it?
- Sharing between graphs by name (X5) is **not** proposed here: it waits for the graph-name scheme with `ontologicant`.

## 5. What this does not do

No network transport (that is ROADMAP row E and `THREAT-MODEL-MCP-HTTP.md`), no fetching of remote content, no change to the grants,
no change to `purge`, and no claim about a remote graph's identity: an address says where a chunk is, and a `yes` says the bytes
matched the pin.
