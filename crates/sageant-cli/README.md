# sageant-cli

The `sageant` command: a durable knowledge store for people and AI agents. You put text in; it keeps every version and
where it came from, finds it again, and lets you archive it, make it unretrievable (forget) or remove it for good
(purge). An AI client can read it, and write to the collections you allow, over MCP.

```
cargo install sageant-cli
sageant put "Owls hunt at night and see well in the dark"   # prints the new chunk's id
sageant search owls
sageant get 0a02                                            # an id prefix is enough if it is unique
```

There is no setup step: the first command creates the store in your user data directory (`sageant where` prints it;
set `SAGEANT_HOME` or pass `--home <DIR>` to move it). `sageant --help` lists the commands: `put get list search history
links link archive unarchive forget purge add export import reindex info where serve trust share unshare pin unpin
budget maintain`.

Link kinds are spelled exactly `PartOf`, `DerivedFrom`, `Cites`, `Related`, `CorroboratedBy` or `ContradictedBy`; `link` and
`archive` print nothing when they work (the exit status says so). `cargo install sageant-cli` builds from source and takes
several minutes (about seven on one Windows machine).

`purge` needs you at a terminal to type a confirmation. `forget` either erases the chunk from the store files or only
makes it unretrievable, depending on the storage backend: `sageant info` says which, and the table in the main README
(<https://github.com/ThinkersJournal/sageant#removing-things>) is the single source. From 0.5.0 `forget` removes the chunk and every
link to or from it, so `sageant links` on the other chunks no longer lists them and an export made afterwards has none for it.
A chunk forgotten under 0.4 or earlier keeps the links made to it before the upgrade. That is how it behaves today, not a promise.

For an AI client: `sageant serve --allow-write notes` speaks MCP on standard input and output, read-only unless you name
collections it may write to. It is meant to be started by an MCP client: run by hand with no client it exits at once with
`cannot start the MCP server: connection closed: initialize request`.

Licensed under either of the Apache License, Version 2.0 (`LICENSE-APACHE`) or the MIT licence (`LICENSE-MIT`), at your
option.
