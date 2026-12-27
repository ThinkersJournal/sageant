# C1 since 2026-11-21: three facts that change the cache note (docs only)

Addendum to `DESIGN-PREWARM-AND-EVICT.md`, which stays the one design note: its section 9 answers Q1 to Q15 and the note is still
waiting to be read. Nothing here is decided. Read at `origin/main` ff71c55d (0.7.2), 2026-12-27. No code, no version.

## 1. Earned trust is built, so Q2 can be looked at again

Q2 reserved a bounded additive trust component in worth at 0 "until X3". X3 is now built as far as it goes: levels are derived in
`sageant-trust`, a level is stored as a snapshot only when the owner runs `sageant trust <id> --save`, and `sageant get` shows a saved
level. Two consequences for worth: a snapshot exists only for chunks the owner chose to rate, so a trust weight would reorder
demotion for those chunks and leave all others alone; and Q3 still holds (the last store is pure LRU, no trust guard), so trust
can only decide which chunk moves down first, never which one survives.

## 2. Forget, then put the same text, stores it again

`sageant forget` makes a chunk unretrievable; putting the same text again stores it again under the same id (board 780 A; the
`forget` help and the READMEs say so since 0.7.2). For C1 this fits: a cache whose last store forgets by LRU should be able to take
the same text back later as an ordinary write. It also raises a question the note does not answer: is that put a **promotion**
(Q13: one store up, once per window) or just a write into the top store?

## 3. A per-store size limit is still a sageant-side scan

The note asks whether PersistAnt can report stored bytes. Read in `persistant-kv` 0.30.2 (the crates.io source on this machine):
a case-insensitive search for `stored_bytes|usage|db_size|approx_size` finds one hit, the word "usage" in an example's help
string, and no capability. Control: `declared_durability` is found in 2 files of the same tree. So the size of a store is still
a scan of the keys (cost grows with the store), or the file size on SQLite and file stores.

## What this changes in the open questions

| Question | Before | Now |
|---|---|---|
| Q2 earned trust in worth | reserved at 0 until X3 | X3 exists, but only for saved snapshots: decide whether the weight is on by default |
| Q13 promotion | one store up, once per window | add: a re-put of forgotten text is a write, not a promotion |
| per-store limit | needs a size row from PersistAnt | still a scan; ask PersistAnt for a row once the design is accepted |

## Recommendation

One: **keep worth-v2's trust weight at 0 by default and add it as a settable, bounded component** (at most a fixed share of the
score, off unless the owner sets it). Reason: only saved snapshots carry trust, so a default weight would treat unrated chunks as
less worthy than rated ones; a setting lets the owner opt in on a store where they rate what they keep. Treat a re-put of
forgotten text as an ordinary write into the top store, and keep the size scan until PersistAnt offers a stored-bytes row.

## Answers

Answered by pm-ants on 2026-12-27 (a cluster answer on the addendum alone; pm-ants had not yet read the base note and says
so if the base note changes one):

1. Yes: a settable, bounded trust weight, off by default, never above a fixed share of the score. Trust stays a tiebreak on
   demotion order and never on survival (Q3 holds).
2. A re-put of forgotten text is a plain write into the top store, not a promotion.
3. Ask the PersistAnt lane for a stored-bytes row after the base note is accepted.

## Questions that remain

Only what the base note's reader changes: pm-ants has still to read `DESIGN-PREWARM-AND-EVICT.md` itself.
