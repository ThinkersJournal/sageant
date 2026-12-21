// SPDX-License-Identifier: MIT OR Apache-2.0
//! `sageant export` and `sageant import`: a plain JSON-lines file of every version of every chunk and every link,
//! for backup and for moving a store. A forgotten chunk's content is not in it, and neither are tombstones or the audit
//! log; forgetting a chunk removes the links made to it (from 0.5.0; older ones stay), and import skips a link whose target is not there. Importing is idempotent: what is already there is skipped.
//!
//! Format: the first line is `{"sageant_export":1}`; then one JSON object per line, either
//! `{"type":"chunk","id","version","collection","kind","content","origin","source","status","created_at"}` (one per
//! version, oldest first) or `{"type":"link","from","from_version","kind","to","created_at"}`. A store that holds
//! shares (X5) writes `{"sageant_export":2}` instead and adds `{"type":"share","collection","chunk","pin","created_at"}`
//! lines (`pin` is a number or null), and a link to a chunk in another graph (X4) is a
//! `{"type":"remote_link","from","from_version","kind","to","stub","created_at"}` line (`to` is the address text
//! `sageant:1:<graph>/<chunk>[@<version>:sha-256:<hash>]`, `stub` is null or `{"label","snippet"}`) and also makes the
//! file version 2. An importer that only knows version 1 refuses such a file whole, since it cannot represent them.
//! Version 1 files are still written whenever there is neither, and still read. A remote link is restored on its
//! source chunk's current version (the version it was made on is in the file but not re-created).
//! Provenance (origin, source, time) is carried as written, because it is your own data being restored.

use std::collections::BTreeMap;
use std::io::Write;

use sageant::{
    Address, Chunk, ChunkId, Error, Filter, LinkKind, NewChunk, Origin, RemoteLink, Status, Stub,
    Timestamp, Writer,
};
use sageant_lexical::TextIndex;
use serde_json::{Value, json};

use super::{App, Failure, fail};

const HEADER: &str = "{\"sageant_export\":1}";
const HEADER_V2: &str = "{\"sageant_export\":2}";
/// The newest export version this build reads.
const NEWEST: u64 = 2;

fn origin_from(name: &str) -> Option<Origin> {
    Some(match name {
        "User" => Origin::User,
        "Tool" => Origin::Tool,
        "Web" => Origin::Web,
        "Agent" => Origin::Agent,
        "Model" => Origin::Model,
        _ => return None,
    })
}

/// Every line of the export, as text (the header first).
pub fn export(app: &App) -> Result<Vec<String>, Failure> {
    let mut refs = app
        .store
        .list(&Filter::new().include_archived().include_superseded())?;
    refs.sort_by(|a, b| (&a.id, a.version).cmp(&(&b.id, b.version)));
    let mut lines = vec![HEADER.to_owned()];
    let mut ids: Vec<ChunkId> = Vec::new();
    for r in &refs {
        let c = app.store.get_version(&r.id, r.version)?;
        if ids.last() != Some(&r.id) {
            ids.push(r.id.clone());
        }
        lines.push(
            json!({
                "type": "chunk", "id": c.id().as_str(), "version": c.version(),
                "collection": c.collection(), "kind": c.kind(), "content": c.content(),
                "origin": format!("{:?}", c.origin()), "source": c.source(),
                "status": format!("{:?}", c.status()), "created_at": c.created_at().0,
            })
            .to_string(),
        );
    }
    let mut collections: Vec<String> = Vec::new();
    for r in &refs {
        let c = app.store.get_version(&r.id, r.version)?;
        if !collections.iter().any(|x| x == c.collection()) {
            collections.push(c.collection().to_owned());
        }
    }
    collections.sort();
    for id in &ids {
        for l in app.store.links_from(id)? {
            lines.push(
                json!({
                    "type": "link", "from": l.from().as_str(), "from_version": l.from_version(),
                    "kind": l.kind().name(), "to": l.to().as_str(), "created_at": l.created_at().0,
                })
                .to_string(),
            );
        }
    }
    let mut shared = false;
    for collection in &collections {
        for s in app.store.shares_in(collection)? {
            shared = true;
            lines.push(
                json!({
                    "type": "share", "collection": s.collection(), "chunk": s.chunk().as_str(),
                    "pin": s.pin(), "created_at": s.at().0,
                })
                .to_string(),
            );
        }
    }
    let mut remote = false;
    for id in &ids {
        for l in app.store.remote_links_from(id)? {
            remote = true;
            let stub = l
                .stub()
                .map(|s| json!({"label": s.label(), "snippet": s.snippet()}));
            lines.push(
                json!({
                    "type": "remote_link", "from": l.from().as_str(), "from_version": l.from_version(),
                    "kind": l.kind().name(), "to": l.target().to_string(), "stub": stub,
                    "created_at": l.created_at().0,
                })
                .to_string(),
            );
        }
    }
    if shared || remote {
        lines[0] = HEADER_V2.to_owned();
    }
    Ok(lines)
}

struct ChunkLine {
    line: usize,
    id: ChunkId,
    version: u32,
    collection: String,
    kind: String,
    content: String,
    origin: Origin,
    source: String,
    archived: bool,
    at: Timestamp,
}

struct ShareLine {
    collection: String,
    chunk: ChunkId,
    pin: Option<u32>,
    at: Timestamp,
}

struct RemoteLine {
    from: ChunkId,
    kind: LinkKind,
    target: Address,
    stub: Option<Stub>,
    at: Timestamp,
}

struct LinkLine {
    from: ChunkId,
    kind: LinkKind,
    to: ChunkId,
    at: Timestamp,
}

fn text(v: &Value, key: &str, n: usize) -> Result<String, Failure> {
    v[key]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| fail(format!("line {n}: missing or non-text \"{key}\"")))
}

fn number(v: &Value, key: &str, n: usize) -> Result<u64, Failure> {
    v[key]
        .as_u64()
        .ok_or_else(|| fail(format!("line {n}: missing or non-number \"{key}\"")))
}

fn id_of(v: &Value, key: &str, n: usize) -> Result<ChunkId, Failure> {
    ChunkId::parse(&text(v, key, n)?)
        .map_err(|_| fail(format!("line {n}: \"{key}\" is not a chunk id")))
}

/// Read the whole file before changing anything: a bad file imports nothing.
/// What a whole export file holds.
struct Parsed {
    chunks: Vec<ChunkLine>,
    links: Vec<LinkLine>,
    shares: Vec<ShareLine>,
    remote_links: Vec<RemoteLine>,
}

fn parse(input: &str) -> Result<Parsed, Failure> {
    let mut lines = input.lines().enumerate().map(|(i, l)| (i + 1, l.trim()));
    let version = match lines.next() {
        Some((_, first)) => serde_json::from_str::<Value>(first)
            .ok()
            .and_then(|v| v["sageant_export"].as_u64())
            .filter(|v| *v >= 1),
        None => None,
    };
    match version {
        Some(v) if v > NEWEST => {
            return Err(fail(format!(
                "this export is version {v}, made by a newer sageant than this one reads (up to {NEWEST}); upgrade sageant to import it"
            )));
        }
        Some(_) => {}
        None => {
            return Err(fail(
                "this is not a sageant export (the first line must be {\"sageant_export\":1}); make one with `sageant export`",
            ));
        }
    }
    let version = version.unwrap_or(1);
    let (mut chunks, mut links, mut shares) = (Vec::new(), Vec::new(), Vec::new());
    let mut remote_links = Vec::new();
    for (n, line) in lines {
        if line.is_empty() {
            continue;
        }
        let v: Value =
            serde_json::from_str(line).map_err(|e| fail(format!("line {n}: not JSON: {e}")))?;
        match v["type"].as_str() {
            Some("chunk") => {
                let origin_name = text(&v, "origin", n)?;
                let item = ChunkLine {
                    line: n,
                    id: id_of(&v, "id", n)?,
                    version: u32::try_from(number(&v, "version", n)?)
                        .map_err(|_| fail(format!("line {n}: version out of range")))?,
                    collection: text(&v, "collection", n)?,
                    kind: text(&v, "kind", n)?,
                    content: text(&v, "content", n)?,
                    origin: origin_from(&origin_name)
                        .ok_or_else(|| fail(format!("line {n}: unknown origin {origin_name:?}")))?,
                    source: text(&v, "source", n)?,
                    archived: text(&v, "status", n)? == "Archived",
                    at: Timestamp(number(&v, "created_at", n)?),
                };
                if item.version == 1 {
                    // The id of a first version is derived from its content: refuse a record that lies about it.
                    let new = NewChunk::new(
                        &item.collection,
                        &item.kind,
                        &item.content,
                        item.origin,
                        &item.source,
                    );
                    let made = Chunk::first_version(new, item.at)
                        .map_err(|e| fail(format!("line {n}: {e}")))?;
                    if made.id() != &item.id {
                        return Err(fail(format!("line {n}: the id does not match the content")));
                    }
                }
                chunks.push(item);
            }
            Some("link") => {
                let kind_name = text(&v, "kind", n)?;
                links.push(LinkLine {
                    from: id_of(&v, "from", n)?,
                    kind: LinkKind::parse(&kind_name)
                        .map_err(|_| fail(format!("line {n}: unknown link kind {kind_name:?}")))?,
                    to: id_of(&v, "to", n)?,
                    at: Timestamp(number(&v, "created_at", n)?),
                });
            }
            Some("share") => {
                if version < 2 {
                    return Err(fail(format!(
                        "line {n}: a share needs an export of version 2 or newer (this file says version {version})"
                    )));
                }
                let pin =
                    match &v["pin"] {
                        Value::Null => None,
                        p => Some(p.as_u64().and_then(|p| u32::try_from(p).ok()).ok_or_else(
                            || fail(format!("line {n}: \"pin\" must be a number or null")),
                        )?),
                    };
                shares.push(ShareLine {
                    collection: text(&v, "collection", n)?,
                    chunk: id_of(&v, "chunk", n)?,
                    pin,
                    at: Timestamp(number(&v, "created_at", n)?),
                });
            }
            Some("remote_link") => {
                if version < 2 {
                    return Err(fail(format!(
                        "line {n}: a remote link needs an export of version 2 or newer (this file says version {version})"
                    )));
                }
                let kind_name = text(&v, "kind", n)?;
                let kind = LinkKind::parse(&kind_name)
                    .map_err(|_| fail(format!("line {n}: unknown link kind {kind_name:?}")))?;
                RemoteLink::check_kind(kind).map_err(|e| fail(format!("line {n}: {e}")))?;
                let stub = match &v["stub"] {
                    Value::Null => None,
                    s => Some(
                        Stub::new(&text(s, "label", n)?, &text(s, "snippet", n)?)
                            .map_err(|e| fail(format!("line {n}: stub: {e}")))?,
                    ),
                };
                remote_links.push(RemoteLine {
                    from: id_of(&v, "from", n)?,
                    kind,
                    target: Address::parse(&text(&v, "to", n)?)
                        .map_err(|e| fail(format!("line {n}: \"to\" is not an address: {e}")))?,
                    stub,
                    at: Timestamp(number(&v, "created_at", n)?),
                });
            }
            _ => {
                return Err(fail(format!(
                    "line {n}: \"type\" must be \"chunk\", \"link\", \"share\" or \"remote_link\""
                )));
            }
        }
    }
    Ok(Parsed {
        chunks,
        links,
        shares,
        remote_links,
    })
}

/// What an import did.
#[derive(Debug, Default)]
pub struct Summary {
    pub chunks: usize,
    pub versions: usize,
    pub links: usize,
    pub shares: usize,
    pub remote_links: usize,
    /// Lines of a kind added in export version 2 (shares and remote links) the file held, applied or not.
    pub v2_lines: usize,
    pub skipped: usize,
}

pub fn import(app: &mut App, input: &str) -> Result<Summary, Failure> {
    let Parsed {
        mut chunks,
        links,
        shares,
        remote_links,
    } = parse(input)?;
    chunks.sort_by(|a, b| (&a.id, a.version, a.line).cmp(&(&b.id, b.version, b.line)));
    let actor = app.actor.clone();
    let mut done = Summary {
        v2_lines: shares.len() + remote_links.len(),
        ..Summary::default()
    };
    let mut archived: BTreeMap<ChunkId, bool> = BTreeMap::new();
    for c in &chunks {
        // A forgotten id stays forgotten: a file made before the forget does not store it again.
        if app.store.tombstone(&c.id)?.is_some() {
            done.skipped += 1;
            continue;
        }
        archived.insert(c.id.clone(), c.archived);
        let result = if c.version == 1 {
            let new = NewChunk::new(&c.collection, &c.kind, &c.content, c.origin, &c.source);
            Writer::put(&mut app.store, new, &actor, c.at)
        } else {
            Writer::supersede(
                &mut app.store,
                &c.id,
                &c.content,
                c.origin,
                &c.source,
                &actor,
                c.at,
            )
        };
        match result {
            Ok(r) => {
                app.retriever.index_mut().index(&r, &c.content)?;
                done.versions += 1;
                if c.version == 1 {
                    done.chunks += 1;
                }
            }
            // Already there (same text), or an earlier version is missing: leave it alone.
            Err(Error::Conflict { .. } | Error::NotFound | Error::Forgotten) => done.skipped += 1,
            Err(e) => return Err(Failure::from(e)),
        }
    }
    for (id, is_archived) in archived {
        if is_archived {
            match Writer::set_status(
                &mut app.store,
                &id,
                Status::Archived,
                &actor,
                "import",
                Timestamp(0),
            ) {
                Ok(()) | Err(Error::BadState(_) | Error::NotFound | Error::Forgotten) => {}
                Err(e) => return Err(Failure::from(e)),
            }
        }
    }
    for l in &links {
        match Writer::link(&mut app.store, &l.from, l.kind, &l.to, &actor, l.at) {
            Ok(()) => done.links += 1,
            Err(Error::DuplicateLink | Error::NotFound | Error::Forgotten | Error::LinkCycle) => {
                done.skipped += 1
            }
            Err(e) => return Err(Failure::from(e)),
        }
    }
    for s in &shares {
        match app.store.share(&s.collection, &s.chunk, s.pin, s.at) {
            Ok(()) => done.shares += 1,
            // Already shared, the collection or chunk is not here, or the pin is for a version this store lacks.
            Err(
                Error::DuplicateLink
                | Error::NotFound
                | Error::Forgotten
                | Error::Invalid("share home" | "share pin"),
            ) => done.skipped += 1,
            Err(e) => return Err(Failure::from(e)),
        }
    }
    for l in &remote_links {
        match app
            .store
            .link_remote(&l.from, l.kind, &l.target, l.stub.clone(), l.at)
        {
            Ok(()) => done.remote_links += 1,
            // Already there, the source is not here, the address is this store's own, the source holds the most
            // links it may, or the stub trips this store's secret screen: leave it out and count it.
            Err(
                Error::DuplicateLink
                | Error::NotFound
                | Error::Forgotten
                | Error::TooLarge { .. }
                | Error::SecretRefused { .. }
                | Error::Invalid("local address"),
            ) => done.skipped += 1,
            Err(e) => return Err(Failure::from(e)),
        }
    }
    Ok(done)
}

/// Write the export to `path`, or to `out` when there is none.
pub fn write_export(
    app: &App,
    path: Option<&std::path::Path>,
    out: &mut dyn Write,
) -> Result<usize, Failure> {
    let lines = export(app)?;
    let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
    match path {
        Some(p) => std::fs::write(p, body)
            .map_err(|e| fail(format!("cannot write {}: {e}", p.display())))?,
        None => out
            .write_all(body.as_bytes())
            .map_err(|e| fail(format!("cannot write: {e}")))?,
    }
    Ok(lines.len() - 1)
}

#[cfg(test)]
mod tests {
    //! Remote links (X4) in an export. The CLI has no command that makes one, so these open two stores directly.
    use super::*;
    use sageant::{Address, GraphId, LinkKind, Pin, Stub};

    fn target(seed: &[u8], text: &str, pinned: bool) -> Address {
        let id = sageant::sha256_hex(text.as_bytes());
        let pin = pinned.then(|| Pin::sha256(2, &sageant::sha256_hex(b"content")).unwrap());
        Address::new(GraphId::from_seed(seed), ChunkId::parse(&id).unwrap(), pin)
    }

    fn put(app: &App, text: &str) -> ChunkId {
        app.store
            .put(
                NewChunk::new("notes", "note", text, Origin::User, "cli"),
                Timestamp(1),
            )
            .unwrap()
            .id
    }

    fn lines_of(app: &App) -> Vec<String> {
        export(app).unwrap()
    }

    #[test]
    fn import_keeps_a_forgotten_id_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::open(dir.path()).unwrap();
        let (gone, kept) = (put(&app, "hawk notes"), put(&app, "owl notes"));
        let before = lines_of(&app).join("\n") + "\n";
        let actor = app.actor.clone();
        Writer::forget(&mut app.store, &gone, &actor, "asked", None, Timestamp(2)).unwrap();
        let s = import(&mut app, &before).unwrap();
        assert_eq!(s.chunks, 0, "the forgotten id is not stored again");
        assert!(s.skipped >= 2, "both chunks are counted as skipped: {s:?}");
        assert!(matches!(app.store.get(&gone), Err(Error::Forgotten)));
        assert!(app.store.tombstone(&gone).unwrap().is_some());
        assert!(app.store.get(&kept).is_ok(), "the other chunk is untouched");
    }

    #[test]
    fn remote_links_round_trip_with_their_pin_and_stub_and_say_version_2() {
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (a, mut b) = (App::open(da.path()).unwrap(), App::open(db.path()).unwrap());
        let id = put(&a, "owl notes");
        assert_eq!(
            lines_of(&a)[0],
            HEADER,
            "no remote link, no share: version 1"
        );
        let (t1, t2) = (target(b"g1", "one", true), target(b"g2", "two", false));
        let stub = Stub::new("A remote label", "a remote snippet").unwrap();
        a.store
            .link_remote(&id, LinkKind::Cites, &t1, Some(stub), Timestamp(7))
            .unwrap();
        a.store
            .link_remote(&id, LinkKind::Related, &t2, None, Timestamp(8))
            .unwrap();
        let lines = lines_of(&a);
        assert_eq!(lines[0], HEADER_V2);
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.contains("\"type\":\"remote_link\""))
                .count(),
            2
        );
        let s = import(&mut b, &(lines.join("\n") + "\n")).unwrap();
        assert_eq!((s.remote_links, s.v2_lines), (2, 2));
        let id_b = id.clone();
        let got = b.store.remote_links_from(&id_b).unwrap();
        assert_eq!(got.len(), 2);
        let cites = got.iter().find(|l| l.kind() == LinkKind::Cites).unwrap();
        assert_eq!(cites.target(), &t1, "address, graph, chunk and pin survive");
        assert_eq!(cites.stub().unwrap().label(), "A remote label");
        assert_eq!(cites.stub().unwrap().snippet(), "a remote snippet");
        assert_eq!(cites.created_at(), Timestamp(7));
        let related = got.iter().find(|l| l.kind() == LinkKind::Related).unwrap();
        assert!(related.stub().is_none() && related.target() == &t2);
        // Idempotent: a second import adds none and counts them skipped.
        let again = import(&mut b, &(lines.join("\n") + "\n")).unwrap();
        assert_eq!(again.remote_links, 0);
        assert!(again.skipped >= 2);
        assert_eq!(b.store.remote_links_from(&id_b).unwrap().len(), 2);
    }

    #[test]
    fn a_bad_remote_link_line_refuses_the_whole_file_and_a_version_1_file_may_not_hold_one() {
        // Both directories are held for the whole test: a store opened on a directory that has been deleted cannot
        // be written on Linux or macOS (this test once built `c` on a temporary that was dropped at once).
        let (da, dc) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (a, mut c) = (App::open(da.path()).unwrap(), App::open(dc.path()).unwrap());
        let id = put(&a, "owl notes");
        a.store
            .link_remote(
                &id,
                LinkKind::Cites,
                &target(b"g1", "one", false),
                None,
                Timestamp(7),
            )
            .unwrap();
        let good = lines_of(&a);
        let rl = good
            .iter()
            .find(|l| l.contains("remote_link"))
            .unwrap()
            .clone();
        let v: Value = serde_json::from_str(&rl).unwrap();
        let mutate = |key: &str, value: Value| {
            let mut v = v.clone();
            v[key] = value;
            let mut all = good.clone();
            let at = all.iter().position(|l| l.contains("remote_link")).unwrap();
            all[at] = v.to_string();
            all.join("\n") + "\n"
        };
        for (key, value, what) in [
            ("to", json!("not an address"), "address"),
            ("kind", json!("PartOf"), "kind"),
            ("stub", json!({"label": "", "snippet": "x"}), "stub"),
            ("created_at", json!("soon"), "created_at"),
        ] {
            let err = import(&mut c, &mutate(key, value)).err().unwrap();
            assert!(err.message.contains("line"), "{what}: {err:?}");
        }
        assert_eq!(
            c.store.list(&Filter::new()).unwrap().len(),
            0,
            "a refused file imports nothing"
        );
        let in_v1 = good.join("\n").replacen(HEADER_V2, HEADER, 1) + "\n";
        let err = import(&mut c, &in_v1).err().unwrap();
        assert!(err.message.contains("version 2"), "{err:?}");
        // A link whose source chunk the file does not hold is skipped, not an error.
        let only_link = format!("{HEADER_V2}\n{rl}\n");
        let s = import(&mut c, &only_link).unwrap();
        assert_eq!((s.remote_links, s.skipped), (0, 1));
        // Refusals leave the store writable and empty: the same store then takes a good file.
        assert_eq!(c.store.list(&Filter::new()).unwrap().len(), 0);
        let whole = import(&mut c, &(good.join("\n") + "\n")).unwrap();
        assert_eq!((whole.chunks, whole.remote_links), (1, 1));
        assert_eq!(c.store.remote_links_from(&id).unwrap().len(), 1);
    }
}
