# Survey: sharing by reference (ROADMAP X5, docs only)

Status: prior-art read for the X5 design note (`DESIGN-SHARING.md`). Fetched 2026-12-16 by web-fetch subagents; **their reports are
model output, checked only for internal consistency, not against the pages**. Where a page was only partly read, or a summary stood in
for the text, it says so. Nothing here was run. Licence-restricted publications were not read.

## What was read, and what was not

| Source | Read | Gap |
|---|---|---|
| Solid Web Access Control (solidproject.org/TR/wac, draft of 2024-05-12) | first ~40k of 65k characters verbatim | rest was a summary; no explicit statement about one item inside a container |
| UCAN specification README (github.com/ucan-wg/spec) | first ~40k of 62k characters verbatim | delegation and revocation specs are separate repositories and were **not read**; the revocation point is from a summary |
| Zanzibar (Google Research page) | the abstract page only | **the paper was not read**; the abstract names no tuples or namespaces |
| Nostr NIP-51 lists | read in full | silent on what happens to a list when an item is deleted |
| AT Protocol record keys (atproto.com/specs/record-key) | read in full | the `app.bsky.graph.list` and `listitem` lexicons returned 404 and were **not read** |
| Matrix spaces (client-server spec) | table of contents only | the Spaces text sits in an unread region; **nothing is claimed about it** |
| GDPR Article 17 (gdpr-info.eu copy) | read in full | the EUR-Lex text was not compared |
| ActivityPub (W3C TR) | first ~40k of 82k characters | the Delete sections come from a **summary**, not the text |
| git-submodule documentation | read in full | silent on a referenced commit that disappears upstream |

## What the pages say (facts only)

1. **Access follows the container unless an item says otherwise (Solid WAC).** A resource's own ACL applies if it exists; otherwise the
   lookup climbs to the parent container, and only the closest ACL counts. `acl:accessTo` names the resource itself; `acl:default` marks
   an authorization a container passes down. Modes are Read, Write, Append (a kind of Write) and Control (the ACL only, not the data).
2. **Delegation only narrows (UCAN).** Each delegated capability "MUST have equal or narrower capabilities from their delegator". A
   capability is subject x command x policy; revocation is a separate, recommended sub-specification (not read).
3. **A central authorisation service is a different design (Zanzibar abstract).** One system stores and evaluates ACLs for many
   products at very large scale. Not the shape of a local store; noted only to say it was considered.
4. **A list refers to items; it does not contain them (Nostr NIP-51).** Items are named by event id (`e`, an exact immutable event, no
   version needed), by address (`a`, a replaceable event, so no version either) or by key (`p`). The list is one event owned and signed
   by its author; the page names no co-owners.
5. **A record is addressed by (account, collection, key) (AT Protocol record keys).** Keys are user-controlled data; this says nothing
   about lists.
6. **Erasure asks other holders to remove copies and links (GDPR Art. 17(2)).** A controller who made data public must take
   "reasonable steps", including technical measures, to tell other controllers to erase "any links to, or copy or replication of" it;
   paragraph 3 lists exceptions. It obliges effort, not success.
7. **Remote deletion is a request (ActivityPub, from a summary).** A receiver SHOULD remove its copy and MAY keep a Tombstone; "nothing
   in the protocol can enforce remote deletion".
8. **A reference records an identifier (git submodule).** The superproject records a commit id and checks that commit out; the page says
   nothing about the commit disappearing.

## What the sources do not settle

Whether a membership record is separate from the item and who may write it (AT Protocol lists, Matrix spaces: unread); what a list does
when an item is removed (NIP-51: silent); how revocation works in detail (UCAN revocation: unread); what Zanzibar's model is (paper
unread). The design note decides these for sageant from its own rules and does not claim the sources agree.
