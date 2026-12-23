# sageant-trust

The mapper from [sageant](https://crates.io/crates/sageant) to [EpistemologicAnt](https://crates.io/crates/epistemologicant-evidence)'s
evidence graph, and the level a claim earns from it.

- `map_claim` reads one chunk and its links and returns the graph (the claim, its evidence, and what those derive from or cite) with the
  evidence it passes on. The evidence tool, reached as `mapped.graph().corroborate(...)`, then says whether two supporters are independent.
- `derive_level` turns that into a `Level` (`low`, `doubtful`, `unproven`, `corroborated`, `well-corroborated`, or `unrated` when there is too
  little evidence to say) with the reasons, from the claim's source record and its independent evidence.

Before the tool is called, the mapper refuses what must never reach it, and says why (in `refusals()`, in `revisions()`, or in the `Refusal` that `import_rating` returns): evidence with a blank source, a rating from another graph
taken as a level, and a source contradicting itself. Each is shown below.

A source is `<origin>/<source text>`, so the same text under two origins is two sources. Everything here reads only: nothing is written, and no
clock, network or model is used (the time is an argument). It stores no trust records of its own: sageant's `PersistStore` can keep a rating as a
snapshot, and `sageant trust <id>` shows one.

## Add it

```toml
[dependencies]
sageant = "0.7"
sageant-trust = "0.7"
epistemologicant-record = "0.0.8"   # only if you call derive_level: it takes a SourceRecord
```

The Rust blocks below are function bodies: paste one into `fn main() { ... }` or a test. `cargo add sageant-trust` alone is not enough: "Map a claim" imports from `sageant` as well, and "Derive its level" also imports from `epistemologicant-record`, so add all three as above. A `Timestamp` wraps a `u64` in a unit you choose (the store only orders by it); the examples use 1, 2, 3 as ticks.

## Map a claim

```rust
use sageant::{LinkKind, MemoryStore, NewChunk, Origin, Timestamp};
use sageant_trust::map_claim;

let mut store = MemoryStore::new();
let claim = store.put(NewChunk::new("notes", "note", "water boils at 100 C", Origin::User, "me"), Timestamp(1)).unwrap().id;
let a = store.put(NewChunk::new("notes", "note", "a textbook says so", Origin::Web, "https://a.example"), Timestamp(2)).unwrap().id;
let b = store.put(NewChunk::new("notes", "note", "a thermometer agrees", Origin::Tool, "thermometer 1"), Timestamp(3)).unwrap().id;
store.link(&claim, LinkKind::CorroboratedBy, &a, Timestamp(4)).unwrap();
store.link(&claim, LinkKind::CorroboratedBy, &b, Timestamp(5)).unwrap();

let mapped = map_claim(&store, &claim).unwrap();
let evidence = mapped.graph().corroborate(mapped.supporters()).unwrap().value;
assert_eq!(evidence.independent_count(), 2);
```

## Derive its level

The owner is whoever the store belongs to: the person who decides what the starting values are. A `Policy` is that set of values, and
`Policy::proposed()` is the proposal (a baseline of 0.5 worth four observations, a half-life of 180 days, three independent supporters for
`well-corroborated`); the owner changes them by building a different `Policy`. `with_configured("<origin>/<source>")` gives the owner's own
notes (here origin `User`, source `me`) a day-one prior, which can lift a claim to `unproven` at most, so only independent corroboration reaches
`corroborated`. `SourceRecord::new(policy.params())` is the (here empty) history of how each source has turned out. `now` is milliseconds on the
same clock as the `Timestamp`s you store with (sageant's own commands use the system clock); the example fixes it so the run repeats.

```rust
use epistemologicant_record::SourceRecord;
use sageant::{LinkKind, MemoryStore, NewChunk, Origin, Timestamp};
use sageant_trust::{Level, Policy, derive_level, map_claim};

let mut store = MemoryStore::new();
let claim = store.put(NewChunk::new("notes", "note", "water boils at 100 C", Origin::User, "me"), Timestamp(1)).unwrap().id;
let a = store.put(NewChunk::new("notes", "note", "a textbook says so", Origin::Web, "https://a.example"), Timestamp(2)).unwrap().id;
let b = store.put(NewChunk::new("notes", "note", "a thermometer agrees", Origin::Tool, "thermometer 1"), Timestamp(3)).unwrap().id;
store.link(&claim, LinkKind::CorroboratedBy, &a, Timestamp(4)).unwrap();
store.link(&claim, LinkKind::CorroboratedBy, &b, Timestamp(5)).unwrap();

let policy = Policy::proposed().with_configured("User/me");
let record = SourceRecord::new(policy.params());
let rating = derive_level(&policy, &record, &map_claim(&store, &claim).unwrap(), 1_000_000).unwrap();
assert_eq!(rating.independent_supporters(), 2);
assert_eq!(rating.level(), Level::Corroborated);
println!("{}: {:?}", rating.level().name(), rating.reasons());
```

## What the mapper refuses

**No source.** Evidence whose chunk has a blank source is not passed on.

```rust
use sageant::{LinkKind, MemoryStore, NewChunk, Origin, Timestamp};
use sageant_trust::{RefusalCase, map_claim};

let mut store = MemoryStore::new();
let claim = store.put(NewChunk::new("notes", "note", "the claim", Origin::User, "me"), Timestamp(1)).unwrap().id;
let nameless = store.put(NewChunk::new("notes", "note", "from nowhere", Origin::Web, ""), Timestamp(2)).unwrap().id;
store.link(&claim, LinkKind::CorroboratedBy, &nameless, Timestamp(3)).unwrap();

let mapped = map_claim(&store, &claim).unwrap();
assert!(mapped.supporters().is_empty());
assert_eq!(mapped.refusals()[0].case(), RefusalCase::MissingSource);
```

**A forgotten source leaves no trace in the claim.** From 0.5.0, forgetting a chunk removes the links made to it, so a claim that lost
evidence that way just has less of it and says nothing about what went; its independent count is the smaller one. Only links removed at
forget time are gone: a store that forgot a chunk under 0.4 or earlier still holds the links made to it, and the mapper still reports those as
`RefusalCase::Removed`.

```rust
use sageant::{LinkKind, MemoryStore, NewChunk, Origin, Timestamp};
use sageant_trust::map_claim;

let mut store = MemoryStore::new();
let claim = store.put(NewChunk::new("notes", "note", "the claim", Origin::User, "me"), Timestamp(1)).unwrap().id;
let gone = store.put(NewChunk::new("notes", "note", "to be forgotten", Origin::Web, "w1"), Timestamp(2)).unwrap().id;
store.link(&claim, LinkKind::CorroboratedBy, &gone, Timestamp(3)).unwrap();
store.forget(&gone, "me", "no longer wanted", None, Timestamp(4)).unwrap();

let mapped = map_claim(&store, &claim).unwrap();
assert!(mapped.supporters().is_empty() && mapped.refusals().is_empty());
```

**A source contradicting itself.** A `contradicted-by` link to a chunk with the claim's own origin and source is a revision, listed in
`revisions()`, not a contradiction.

```rust
use sageant::{LinkKind, MemoryStore, NewChunk, Origin, Timestamp};
use sageant_trust::map_claim;

let mut store = MemoryStore::new();
let claim = store.put(NewChunk::new("notes", "note", "it is 90 C", Origin::User, "me"), Timestamp(1)).unwrap().id;
let revised = store.put(NewChunk::new("notes", "note", "no, it is 100 C", Origin::User, "me"), Timestamp(2)).unwrap().id;
store.link(&claim, LinkKind::ContradictedBy, &revised, Timestamp(3)).unwrap();

let mapped = map_claim(&store, &claim).unwrap();
assert_eq!(mapped.revisions(), &[revised]);
assert!(mapped.contradictors().is_empty());
```

**A rating from another graph.** `import_rating` takes it as one more piece of evidence with the remote as its source, and keeps the level it
claimed only as text for display. It refuses a blank source (shown below), a second rating from the same remote (shown), and a rating about a different claim (`WrongClaim`, not shown).

```rust
use sageant::{MemoryStore, NewChunk, Origin, Timestamp};
use sageant_trust::{ImportedRating, RefusalCase, map_claim};

let mut store = MemoryStore::new();
let claim = store.put(NewChunk::new("notes", "note", "the claim", Origin::User, "me"), Timestamp(1)).unwrap().id;
let mut mapped = map_claim(&store, &claim).unwrap();

let rating = ImportedRating::new(&claim, "graph-b/alice", "well-corroborated");
mapped.import_rating(&rating).unwrap();
assert_eq!(mapped.imported()[0].claimed(), "well-corroborated"); // text only, never a level

let again = mapped.import_rating(&rating).unwrap_err();
assert_eq!(again.case(), RefusalCase::DuplicateImport);
let nameless = mapped.import_rating(&ImportedRating::new(&claim, " ", "low")).unwrap_err();
assert_eq!(nameless.case(), RefusalCase::MissingSource);
```

Licensed under either of Apache License 2.0 or MIT, at your option.
