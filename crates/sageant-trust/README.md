# sageant-trust

The mapper from [sageant](https://crates.io/crates/sageant) to [EpistemologicAnt](https://crates.io/crates/epistemologicant-evidence)'s
evidence graph. `map_claim` reads one chunk and its links and returns the graph (the claim, its evidence, and what those derive
from or cite) with the evidence it passes on. The evidence tool then says whether two supporters are independent.

Before the tool is called, the mapper refuses what must never reach it, and says why in `refusals()`:

- evidence whose chunk has a blank source;
- evidence from a chunk that was forgotten or purged;
- a `contradicted-by` link to a chunk with the claim's own origin and source: that is a revision (`revisions()`), not a contradiction;
- a rating from another graph as a level: `import_rating` takes it as evidence with the remote as its source, and keeps the level it
  claimed only as text.

A source is `<origin>/<source text>`, so the same text under two origins is two sources. Reads only: nothing is written, and no clock,
network or model is used. This crate derives no trust levels, stores no trust records and shows nothing; those wait for the owner's defaults.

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

Licensed under either of Apache License 2.0 or MIT, at your option.
