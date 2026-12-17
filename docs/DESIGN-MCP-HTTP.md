# Design note: how MCP over HTTP would be built (ROADMAP row E, option B)

Status: **a design note. Nothing is built, and nothing here changes the PM's 2026-11-17 decision** (option A, "not now"; open when a
named consumer asks, see `THREAT-MODEL-MCP-HTTP.md` section 8). Written 2026-12-17 by the `sageant` lane for `sageant` 0.5.6, so that
if a consumer asks the work is priced and the order of work is known. It builds on `THREAT-MODEL-MCP-HTTP.md`, which is the
authority on what must be true; this note says how, and what it costs. Two things must be done **before building** and are not done
here: re-read the current MCP specification's transport and authorisation sections, and re-check the HTTP transport feature the MCP
library (`rmcp`, now used with `server` and `transport-io` only) offers at the version then current. Anything below about that
library's API is an expectation to confirm, not a fact.

## 1. Shape

A new crate, **`sageant-mcp-http`**, so that `sageant-mcp` and `sageant-cli` do not gain an HTTP stack and a stdio-only install stays
small (threat T10). It depends on `sageant-mcp` for `Tools`, `Grants`, `Limits` and `McpServer`, which are already tested without a
transport, and adds only what a network listener needs. `sageant serve` stays as it is; a second command, `sageant serve-http`,
exists only when the CLI is built with a feature that pulls the new crate in, so `cargo install sageant-cli` is unchanged.

## 2. Layers, outermost first

Every request passes these in order; a refusal at one layer never reaches the next, and no refusal carries stored text.

1. **Bind:** loopback only (`127.0.0.1` and `::1`). A non-loopback address is refused at start without TLS, and TLS is option C, not
   built here (T4).
2. **`Host` and `Origin` check:** `Host` must be the loopback name and port the server bound; a request with an `Origin` header must
   name an origin on an allow list that is empty by default (T3, the rebinding case).
3. **Size, concurrency and time limits:** a maximum request body, a concurrency cap and a per-request timeout (T6).
4. **Authentication:** `Authorization: Bearer <token>`; a missing or unknown token is refused with 401 and a body that says nothing
   about why (T1, T13). Tokens are compared in constant time against stored hashes.
5. **Rate limit and `put` quota,** per token (T6), kept in memory and reset on restart (a restart is a reason to start with a
   full quota being acceptable for a loopback service; a persistent counter is a later change if wanted).
6. **MCP handling:** a `Tools` built per token, from that token's grants (section 3), then the existing tool code.

The server is stateless where the library allows (T14); if it cannot be, a session id is random and bound to the token that opened
it.

## 3. Tokens and grants

- **Where they live:** a file beside the store, not in it (T13): one record per token with a name, the hash of the token (a
  slow-enough hash is unnecessary for a 256-bit random secret; SHA-256 is enough), its read and write grants, whether `forget` is
  granted, an optional expiry and a revoked flag. The file's permissions are owner-only.
- **Who mints them:** the person, on the command line only: `sageant token add <name> --read <collection>... [--write <collection>...]
  [--forget] [--expires <date>]` prints the token once; `token list` shows names and grants, never tokens; `token revoke <name>`.
  There is no way to mint, list or change a token over HTTP (threat model section 5).
- **What a token holds:** a read grant per collection (a change from stdio, where reads are open; threat T7), a write grant per
  collection, and `forget` off unless granted (T11). `purge` is not a tool and stays one.
- **Mapping to the code:** `Grants` today holds writes only; an HTTP profile needs a read set as well, so `Grants` gains an optional
  read set (`None` = everything, which keeps stdio unchanged) and every read tool filters by it. That is a change inside
  `sageant-mcp`, and under the mcpant hold it waits for `pm-platform` (see `PROPOSAL-MCP-CROSS-GRAPH.md`).
- **Attribution:** the actor is `mcp/http:<token name>` (T8); writes keep origin `Agent`. A failed authentication is logged as a
  count with the source address and a token prefix of at most 4 characters, never content.

## 4. Start-up refusals

The server refuses to start (and says why, in words that hold no stored text) when: a token allows writes and the secret screen is
off (T12); the bind address is not loopback; no token exists; the token file is readable by other users; or the store format is newer
than the build supports.

## 5. What it costs

- **Work, in order:** (1) the read set in `Grants` and the filtering in every read tool, with tests over stdio; (2) the token file
  and `sageant token`; (3) the crate with layers 1 to 4; (4) layer 5; (5) the refutation tests of threat model section 9, each red
  first; (6) a mutation run on the new crate and the changed `sageant-mcp` code, and a fresh-eyes trial from the README.
- **Dependencies:** an HTTP server stack and its transitive tree enter the build (T10), only for `sageant-mcp-http`. `cargo deny`,
  the MSRV, `package_metadata` and the install smoke are checked per PR as for every crate; the new crate joins the single version
  number of the project.
- **Not part of it:** TLS and OAuth (option C), a public listener, multi-user stores, and any remote fetching of other graphs' content.

## 6. Questions that remain CireSnave's

The five questions of threat model section 8 stand; this note assumes the answers "yes" to per-collection reads and "command line
only" to token minting, and "no forget grant by default", and nothing here is built until they are answered and a consumer is named.
