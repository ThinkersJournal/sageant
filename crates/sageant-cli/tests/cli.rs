// SPDX-License-Identifier: MIT OR Apache-2.0
//! The `sageant` command line. Written before the code. The first-run path is a release gate: a fresh install
//! must work with no setup step, so every test starts from an empty home directory.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

fn sageant(home: &std::path::Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_sageant"));
    c.env("SAGEANT_HOME", home).stdin(Stdio::null());
    c
}

fn run(home: &std::path::Path, args: &[&str]) -> Output {
    sageant(home).args(args).output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// `put` prints the new chunk's full id on stdout and nothing else there.
fn put(home: &std::path::Path, text: &str) -> String {
    let o = run(home, &["put", text]);
    assert!(o.status.success(), "{}", err(&o));
    let id = out(&o).trim().to_owned();
    assert_eq!(id.len(), 64, "{id:?}");
    id
}

#[test]
fn a_fresh_install_works_with_no_setup() {
    let home = tempfile::tempdir().unwrap();
    // No `init`: the very first command creates what it needs.
    let id = put(home.path(), "the borrow checker enforces ownership");
    put(home.path(), "tomatoes need sun");

    let got = run(home.path(), &["get", &id]);
    assert!(got.status.success(), "{}", err(&got));
    let text = out(&got);
    assert!(text.contains("the borrow checker enforces ownership"));
    assert!(
        text.contains("origin: User") && text.contains("collection: notes"),
        "{text}"
    );

    let list = out(&run(home.path(), &["list"]));
    assert_eq!(list.lines().count(), 2, "{list}");
    assert!(list.contains(&id));

    let found = out(&run(home.path(), &["search", "ownership"]));
    assert_eq!(found.lines().count(), 1, "{found}");
    assert!(found.contains(&id[..8]));
}

#[test]
fn an_id_prefix_is_enough_and_an_ambiguous_or_unknown_one_says_so() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "alpha");
    let short = &id[..10];
    assert!(out(&run(home.path(), &["get", short])).contains("alpha"));
    let none = run(home.path(), &["get", "ffffffff"]);
    assert_eq!(none.status.code(), Some(1));
    assert!(err(&none).contains("no chunk"), "{}", err(&none));
    // An empty prefix matches everything once there is more than one chunk.
    put(home.path(), "beta");
    let many = run(home.path(), &["get", ""]);
    assert_eq!(many.status.code(), Some(1));
    assert!(err(&many).contains("more than one"), "{}", err(&many));
}

#[test]
fn a_forgotten_chunk_is_unreadable_unsearchable_and_called_forgotten() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "forget this sentence");
    let f = run(home.path(), &["forget", &id, "--reason", "asked"]);
    assert!(f.status.success(), "{}", err(&f));
    let got = run(home.path(), &["get", &id]);
    assert_eq!(got.status.code(), Some(1));
    assert!(err(&got).contains("forgotten"), "{}", err(&got));
    assert!(
        out(&run(home.path(), &["search", "sentence"]))
            .trim()
            .is_empty()
    );
}

#[test]
fn an_older_sqlite_home_makes_a_forgotten_chunk_unretrievable_and_says_it_is_not_erased() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "older home sentence to forget");
    // A store made before the backend record: plain SQLite, which overwrites the stored copy but can leave fragments.
    std::fs::write(home.path().join("backend"), "sqlite\n").unwrap();
    let info = out(&run(home.path(), &["info"]));
    assert!(info.contains("forget: unretrievable only"), "{info}");
    let f = run(home.path(), &["forget", &id]);
    assert!(f.status.success(), "{}", err(&f));
    let said = out(&f).to_lowercase();
    assert!(
        said.contains("unretrievable, not erased") && !said.contains("erased from"),
        "{said}"
    );
    let got = run(home.path(), &["get", &id]);
    assert_eq!(got.status.code(), Some(1));
    assert!(err(&got).contains("forgotten"), "{}", err(&got));
}

#[test]
fn purge_needs_a_person_at_a_terminal() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "keep me");
    // stdin is not a terminal here, so there is no person to confirm.
    let p = run(home.path(), &["purge", &id]);
    assert_eq!(p.status.code(), Some(2));
    assert!(err(&p).contains("terminal"), "{}", err(&p));
    assert!(
        out(&run(home.path(), &["get", &id])).contains("keep me"),
        "a refused purge changes nothing"
    );
}

#[test]
fn archive_hides_a_chunk_from_search_and_list_until_asked() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "archived words");
    assert!(run(home.path(), &["archive", &id]).status.success());
    assert!(
        out(&run(home.path(), &["search", "archived"]))
            .trim()
            .is_empty()
    );
    assert!(out(&run(home.path(), &["list"])).trim().is_empty());
    assert!(out(&run(home.path(), &["list", "--all"])).contains(&id));
}

#[test]
fn history_links_and_where_work() {
    let home = tempfile::tempdir().unwrap();
    let a = put(home.path(), "first");
    let b = put(home.path(), "second");
    assert!(
        run(home.path(), &["link", &a, "Related", &b])
            .status
            .success()
    );
    let l = out(&run(home.path(), &["links", &a]));
    assert!(l.contains("Related") && l.contains(&b), "{l}");
    let w = out(&run(home.path(), &["where"]));
    assert!(w.trim().starts_with(home.path().to_str().unwrap()), "{w}");
}

#[test]
fn help_lists_every_command_and_an_unknown_one_fails() {
    let home = tempfile::tempdir().unwrap();
    let help = out(&run(home.path(), &["--help"]));
    for c in [
        "put",
        "get",
        "list",
        "search",
        "history",
        "links",
        "link",
        "archive",
        "forget",
        "purge",
        "add",
        "unarchive",
        "export",
        "import",
        "serve",
        "where",
    ] {
        assert!(help.contains(c), "help should mention {c}:\n{help}");
    }
    assert!(!run(home.path(), &["frobnicate"]).status.success());
}

/// A line-oriented JSON-RPC session with `sageant serve`.
struct Session {
    child: std::process::Child,
    lines: std::sync::mpsc::Receiver<String>,
    next: u64,
}

impl Session {
    fn start(home: &std::path::Path, extra: &[&str]) -> Self {
        let mut child = sageant(home)
            .arg("serve")
            .args(extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for l in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
        let mut s = Self {
            child,
            lines,
            next: 1,
        };
        let init = s.request(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}),
        );
        assert!(
            init["result"]["capabilities"]["tools"].is_object(),
            "{init}"
        );
        s.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        s
    }

    fn send(&mut self, v: &Value) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self
                .lines
                .recv_timeout(Duration::from_secs(20))
                .expect("a reply in time");
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == id {
                return v;
            }
        }
    }

    fn call(&mut self, tool: &str, args: Value) -> Value {
        self.request("tools/call", json!({"name": tool, "arguments": args}))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn serve_speaks_mcp_with_ten_tools_no_purge_and_writes_only_where_granted() {
    let home = tempfile::tempdir().unwrap();
    let mut s = Session::start(home.path(), &["--allow-write", "notes"]);
    let tools = s.request("tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 10, "{names:?}");
    assert!(names.iter().all(|n| !n.contains("purge")));

    let put = s.call(
        "sageant_put",
        json!({"collection": "notes", "kind": "note", "content": "from an agent"}),
    );
    assert_ne!(put["result"]["isError"], json!(true), "{put}");
    let body: Value =
        serde_json::from_str(put["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let id = body["id"].as_str().unwrap().to_owned();

    // No grant for another collection.
    let denied = s.call(
        "sageant_put",
        json!({"collection": "private", "kind": "note", "content": "x"}),
    );
    assert_eq!(denied["result"]["isError"], json!(true), "{denied}");
    drop(s);

    // The agent's chunk is in the same store the command line reads, marked as an agent's.
    let got = out(&run(home.path(), &["get", &id]));
    assert!(
        got.contains("from an agent") && got.contains("origin: Agent"),
        "{got}"
    );
}

#[test]
fn serve_without_a_grant_is_read_only() {
    let home = tempfile::tempdir().unwrap();
    put(home.path(), "already here");
    let mut s = Session::start(home.path(), &[]);
    let denied = s.call(
        "sageant_put",
        json!({"collection": "notes", "kind": "note", "content": "x"}),
    );
    assert_eq!(denied["result"]["isError"], json!(true), "{denied}");
    let found = s.call("sageant_search", json!({"query": "already"}));
    let body: Value =
        serde_json::from_str(found["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        body["hits"].as_array().unwrap().len(),
        1,
        "the server sees what the command line stored"
    );
}

#[test]
fn the_backend_persistant_chose_is_recorded_and_info_says_why() {
    let home = tempfile::tempdir().unwrap();
    put(home.path(), "recorded");
    let recorded = std::fs::read_to_string(home.path().join("backend")).unwrap();
    assert!(
        !recorded.trim().is_empty(),
        "the first run records the chosen backend id"
    );
    let info = out(&run(home.path(), &["info"]));
    assert!(
        info.contains(&format!("backend: {}", recorded.trim())),
        "{info}"
    );
    assert!(
        info.lines().count() <= 5,
        "plain info is a short summary:\n{info}"
    );
    assert!(
        info.contains("--verbose"),
        "and says how to get more:\n{info}"
    );
    let full = out(&run(home.path(), &["info", "--verbose"]));
    assert!(
        full.lines().count() > 4 && full.contains(&format!("backend: {}", recorded.trim())),
        "the reasons PersistAnt gave are listed with --verbose:\n{full}"
    );
}

#[test]
fn history_shows_a_readable_utc_time_and_keeps_epoch_milliseconds_behind_a_flag() {
    let home = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let real = put(other.path(), "x");
    let file = home.path().join("t.jsonl");
    std::fs::write(
        &file,
        format!(
            "{{\"sageant_export\":1}}\n{}\n",
            serde_json::json!({"type":"chunk","id":real,"version":1,"collection":"notes","kind":"note","content":"x","origin":"User","source":"cli","status":"Active","created_at":1_000_000_000_000u64})
        ),
    )
    .unwrap();
    assert!(
        run(home.path(), &["import", file.to_str().unwrap()])
            .status
            .success()
    );
    let h = out(&run(home.path(), &["history", &real]));
    assert!(h.contains("created 2001-09-09 01:46:40 UTC"), "{h}");
    let raw = out(&run(home.path(), &["history", "--epoch-ms", &real]));
    assert!(raw.contains("created 1000000000000 "), "{raw}");
}

#[cfg(windows)]
#[test]
fn where_prints_one_kind_of_slash_on_windows() {
    let home = tempfile::tempdir().unwrap();
    let slashed = home.path().to_str().unwrap().replace('\\', "/");
    let w = out(&run(home.path(), &["--home", &slashed, "where"]));
    assert!(!w.contains('/'), "{w}");
    let i = out(&run(home.path(), &["--home", &slashed, "info"]));
    assert!(!i.lines().next().unwrap().contains('/'), "{i}");
}

#[test]
fn a_store_from_before_the_record_keeps_working_and_gets_one() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "old store");
    std::fs::remove_file(home.path().join("backend")).unwrap();
    assert!(out(&run(home.path(), &["get", &id[..8]])).contains("old store"));
    assert!(home.path().join("backend").exists());
}

#[test]
fn an_unknown_recorded_backend_is_refused_without_touching_the_data() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "keep");
    std::fs::write(home.path().join("backend"), "no-such-backend\n").unwrap();
    let o = run(home.path(), &["get", &id[..8]]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        err(&o).contains("no-such-backend") && err(&o).contains("backend"),
        "{}",
        err(&o)
    );
    std::fs::remove_file(home.path().join("backend")).unwrap();
    assert!(
        out(&run(home.path(), &["get", &id[..8]])).contains("keep"),
        "the data was never touched"
    );
}

#[test]
fn a_bad_prefix_says_how_many_chunks_there_are() {
    let home = tempfile::tempdir().unwrap();
    put(home.path(), "one");
    put(home.path(), "two");
    let none = run(home.path(), &["get", "ffffffffff"]);
    assert!(err(&none).contains("2 chunks"), "{}", err(&none));
}

// ---- export, import, unarchive (row D) ----

fn export(home: &std::path::Path) -> String {
    let o = run(home, &["export"]);
    assert!(o.status.success(), "{}", err(&o));
    out(&o)
}

#[test]
fn unarchive_brings_a_chunk_back() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "come back");
    assert!(run(home.path(), &["archive", &id]).status.success());
    assert!(out(&run(home.path(), &["list"])).trim().is_empty());
    let u = run(home.path(), &["unarchive", &id[..8]]);
    assert!(u.status.success(), "{}", err(&u));
    assert!(out(&run(home.path(), &["list"])).contains(&id));
    assert!(out(&run(home.path(), &["search", "come"])).contains(&id[..8]));
}

#[test]
fn export_then_import_rebuilds_the_store_in_a_fresh_home() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let one = put(a.path(), "first note about owls");
    let two = put(a.path(), "second note about tomatoes");
    let three = put(a.path(), "archived note");
    assert!(
        run(a.path(), &["link", &one, "Related", &two])
            .status
            .success()
    );
    assert!(run(a.path(), &["archive", &three]).status.success());
    let dump = export(a.path());
    assert!(
        dump.lines().next().unwrap().contains("sageant_export"),
        "{dump}"
    );

    let file = a.path().join("dump.jsonl");
    std::fs::write(&file, &dump).unwrap();
    let imp = run(b.path(), &["import", file.to_str().unwrap()]);
    assert!(imp.status.success(), "{}", err(&imp));
    assert!(err(&imp).contains("3 chunks"), "{}", err(&imp));

    // The same ids, text, links and archive state; and search works (the index was rebuilt).
    assert!(out(&run(b.path(), &["get", &one[..8]])).contains("first note about owls"));
    assert!(out(&run(b.path(), &["links", &one])).contains(&two));
    assert!(out(&run(b.path(), &["list"])).contains(&two));
    assert!(
        !out(&run(b.path(), &["list"])).contains(&three),
        "the archived chunk stays archived"
    );
    assert!(out(&run(b.path(), &["list", "--all"])).contains(&three));
    assert_eq!(out(&run(b.path(), &["search", "owls"])).lines().count(), 1);
    // Exporting the copy gives the same dump.
    assert_eq!(export(b.path()), dump);
}

#[test]
fn every_version_of_a_chunk_travels_and_importing_twice_adds_nothing() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let id = put(a.path(), "version one");
    // A second version through the MCP-free path: supersede via the library is not on the CLI, so use history of a
    // chunk that was written twice with the same text is impossible; import a hand-written two-version export.
    let dump = format!(
        "{{\"sageant_export\":1}}\n{}",
        [
            serde_json::json!({"type":"chunk","id":id,"version":1,"collection":"notes","kind":"note","content":"version one","origin":"User","source":"cli","status":"Active","created_at":1}),
            serde_json::json!({"type":"chunk","id":id,"version":2,"collection":"notes","kind":"note","content":"version two","origin":"User","source":"cli","status":"Active","created_at":2}),
        ]
        .iter()
        .map(|v| format!("{v}\n"))
        .collect::<String>()
    );
    let file = a.path().join("two.jsonl");
    std::fs::write(&file, dump).unwrap();
    assert!(
        run(b.path(), &["import", file.to_str().unwrap()])
            .status
            .success()
    );
    let h = out(&run(b.path(), &["history", &id]));
    assert!(
        h.contains("version one") && h.contains("version two"),
        "{h}"
    );
    let again = run(b.path(), &["import", file.to_str().unwrap()]);
    assert!(again.status.success(), "{}", err(&again));
    assert!(err(&again).contains("skipped"), "{}", err(&again));
    assert_eq!(out(&run(b.path(), &["history", &id])).lines().count(), 2);
}

#[test]
fn a_bad_import_file_is_refused_whole_and_names_the_line() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("bad.jsonl");
    std::fs::write(&file, "not json at all\n").unwrap();
    let o = run(home.path(), &["import", file.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("export"), "{}", err(&o));
    // A good header and a broken second record: nothing is imported.
    let other = tempfile::tempdir().unwrap();
    let real = put(other.path(), "x"); // the id a first version of "x" in notes really has
    let good = format!(
        "{{\"sageant_export\":1}}\n{}\n{{\"type\":\"chunk\"}}\n",
        serde_json::json!({"type":"chunk","id":real,"version":1,"collection":"notes","kind":"note","content":"x","origin":"User","source":"cli","status":"Active","created_at":1})
    );
    std::fs::write(&file, good).unwrap();
    let o = run(home.path(), &["import", file.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("line 3"), "{}", err(&o));
    assert!(
        out(&run(home.path(), &["list", "--all"])).trim().is_empty(),
        "nothing was imported"
    );
}

#[test]
fn an_import_file_with_a_remote_link_record_is_refused_whole_not_silently_dropped() {
    // Export and import carry local chunks and links only; a record of any other type must not be skipped,
    // because a skipped record would look like a successful import of a file that said more.
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("remote.jsonl");
    let other = tempfile::tempdir().unwrap();
    let real = put(other.path(), "x");
    let body = format!(
        "{{\"sageant_export\":1}}\n{}\n{}\n",
        serde_json::json!({"type":"chunk","id":real,"version":1,"collection":"notes","kind":"note","content":"x","origin":"User","source":"cli","status":"Active","created_at":1}),
        serde_json::json!({"type":"remote_link","from":real,"kind":"cites","to":"sageant:1:aa/bb"})
    );
    std::fs::write(&file, body).unwrap();
    let o = run(home.path(), &["import", file.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("line 3"), "{}", err(&o));
    assert!(
        out(&run(home.path(), &["list", "--all"])).trim().is_empty(),
        "nothing was imported"
    );
}

#[test]
fn a_forgotten_chunk_is_not_in_the_export() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "secret sentence to forget");
    put(home.path(), "keeper");
    assert!(run(home.path(), &["forget", &id]).status.success());
    let dump = export(home.path());
    assert!(
        !dump.contains("secret sentence") && !dump.contains(&id),
        "{dump}"
    );
    assert!(dump.contains("keeper"));
}

#[test]
fn forgetting_a_chunk_removes_the_links_made_to_it_and_an_older_export_with_one_still_imports() {
    let home = tempfile::tempdir().unwrap();
    let keeper = put(home.path(), "the keeper chunk");
    let gone = put(home.path(), "words that will be forgotten");
    let l = run(home.path(), &["link", &keeper, "Related", &gone]);
    assert!(l.status.success(), "{}", err(&l));
    let line = format!("{keeper} --Related--> {gone}");
    assert_eq!(out(&run(home.path(), &["links", &keeper])).trim(), line);
    // An export made before the forget, as an older sageant would have kept it: the link is in it.
    let before = export(home.path());
    let is_link = |l: &&str| l.contains("\"type\":\"link\"");
    assert_eq!(before.lines().filter(is_link).count(), 1, "{before}");

    assert!(run(home.path(), &["forget", &gone]).status.success());

    // The link is gone from the keeper, and an export made now has no line that names the forgotten chunk.
    assert!(
        out(&run(home.path(), &["links", &keeper]))
            .trim()
            .is_empty()
    );
    let dump = export(home.path());
    assert!(!dump.contains("words that will be forgotten"), "{dump}");
    assert!(!dump.contains(&gone), "{dump}");
    assert_eq!(dump.lines().filter(is_link).count(), 0, "{dump}");

    // The older file, with the forgotten chunk's own lines taken out, still imports: the link is skipped, its target is missing.
    let old: String = before
        .lines()
        .filter(|l| is_link(l) || !l.contains(&gone))
        .map(|l| format!("{l}\n"))
        .collect();
    let file = home.path().join("old.jsonl");
    std::fs::write(&file, &old).unwrap();
    let other = tempfile::tempdir().unwrap();
    let imp = run(other.path(), &["import", file.to_str().unwrap()]);
    assert!(imp.status.success(), "{}", err(&imp));
    assert!(
        err(&imp).contains("imported 1 chunks (1 versions), 0 links; skipped 1"),
        "{}{}",
        out(&imp),
        err(&imp)
    );
    assert!(
        out(&run(other.path(), &["links", &keeper]))
            .trim()
            .is_empty()
    );
}

#[test]
fn an_import_record_whose_id_does_not_match_its_content_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("lie.jsonl");
    let lie = format!(
        "{{\"sageant_export\":1}}
{}
",
        serde_json::json!({"type":"chunk","id":"ab".repeat(32),"version":1,"collection":"notes","kind":"note","content":"x","origin":"User","source":"cli","status":"Active","created_at":1})
    );
    std::fs::write(&file, lie).unwrap();
    let o = run(home.path(), &["import", file.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        err(&o).contains("does not match the content"),
        "{}",
        err(&o)
    );
}

// ---- `sageant add <folder>` (row D) ----

fn write(path: &std::path::Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn add_puts_every_text_file_in_a_folder_and_records_where_it_came_from() {
    let home = tempfile::tempdir().unwrap();
    let notes = tempfile::tempdir().unwrap();
    write(&notes.path().join("owls.txt"), "Owls hunt at night.");
    write(
        &notes.path().join("deep/er/garden.md"),
        "# Tomatoes\nneed sun",
    );
    write(&notes.path().join("image.png"), "not text we should read");
    write(&notes.path().join("empty.txt"), "");
    std::fs::write(notes.path().join("binary.txt"), [0xff, 0xfe, 0x00, 0x80]).unwrap();
    let o = run(home.path(), &["add", notes.path().to_str().unwrap()]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(err(&o).contains("added 2"), "{}", err(&o));
    assert_eq!(out(&run(home.path(), &["list"])).lines().count(), 2);
    assert_eq!(
        out(&run(home.path(), &["search", "owls"])).lines().count(),
        1
    );
    let id = out(&run(home.path(), &["search", "tomatoes"]))
        .split_whitespace()
        .nth(1)
        .unwrap()
        .to_owned();
    let shown = out(&run(home.path(), &["get", &id[..8]]));
    assert!(
        shown.contains("source: deep/er/garden.md"),
        "the relative path is the source:\n{shown}"
    );
    assert!(shown.contains("origin: User"), "{shown}");
}

#[test]
fn adding_the_same_folder_again_adds_nothing() {
    let home = tempfile::tempdir().unwrap();
    let notes = tempfile::tempdir().unwrap();
    write(&notes.path().join("a.txt"), "alpha");
    assert!(
        run(home.path(), &["add", notes.path().to_str().unwrap()])
            .status
            .success()
    );
    let again = run(home.path(), &["add", notes.path().to_str().unwrap()]);
    assert!(again.status.success());
    assert!(
        err(&again).contains("added 0") && err(&again).contains("already present"),
        "{}",
        err(&again)
    );
    assert_eq!(out(&run(home.path(), &["list"])).lines().count(), 1);
}

#[test]
fn add_refuses_a_missing_folder_and_a_file() {
    let home = tempfile::tempdir().unwrap();
    let none = run(
        home.path(),
        &["add", home.path().join("nope").to_str().unwrap()],
    );
    assert_eq!(none.status.code(), Some(1));
    assert!(err(&none).contains("folder"), "{}", err(&none));
    let file = home.path().join("f.txt");
    std::fs::write(&file, "x").unwrap();
    assert_eq!(
        run(home.path(), &["add", file.to_str().unwrap()])
            .status
            .code(),
        Some(1)
    );
}

/// Make `link` point at `target`: a symbolic link where the platform allows one, else (Windows without the
/// privilege) a directory junction, which needs none. Returns false only if neither could be made.
fn link_dir(target: &std::path::Path, link: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
            || Command::new("cmd")
                .args([
                    "/C",
                    "mklink",
                    "/J",
                    link.to_str().unwrap(),
                    target.to_str().unwrap(),
                ])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
    }
}

#[test]
fn add_never_reads_outside_the_folder_through_a_link_to_another_directory() {
    let home = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write(
        &outside.path().join("secret.txt"),
        "TOPSECRETMARKER outside the folder",
    );
    let notes = tempfile::tempdir().unwrap();
    write(&notes.path().join("inside.txt"), "an ordinary note");
    assert!(
        link_dir(outside.path(), &notes.path().join("escape")),
        "the test needs to be able to make a directory link (symlink or junction); it could not, so it proves nothing"
    );
    let o = run(home.path(), &["add", notes.path().to_str().unwrap()]);
    assert!(
        err(&o).contains("skipped: 1 links, 0 outside the folder"),
        "a directory link is skipped and counted as a link: {}",
        err(&o)
    );
    assert!(o.status.success(), "{}", err(&o));
    assert!(
        out(&run(home.path(), &["search", "TOPSECRETMARKER"]))
            .trim()
            .is_empty(),
        "outside content was read"
    );
    assert_eq!(
        out(&run(home.path(), &["list"])).lines().count(),
        1,
        "only the file inside was added"
    );
    assert_eq!(
        out(&run(home.path(), &["search", "ordinary"]))
            .lines()
            .count(),
        1
    );
}

#[cfg(unix)]
#[test]
fn add_never_follows_a_symlink_to_a_file_outside_the_folder() {
    let home = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write(
        &outside.path().join("secret.txt"),
        "TOPSECRETMARKER in a file outside",
    );
    let notes = tempfile::tempdir().unwrap();
    write(&notes.path().join("inside.txt"), "an ordinary note");
    std::os::unix::fs::symlink(
        outside.path().join("secret.txt"),
        notes.path().join("link.txt"),
    )
    .unwrap();
    let o = run(home.path(), &["add", notes.path().to_str().unwrap()]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(
        out(&run(home.path(), &["search", "TOPSECRETMARKER"]))
            .trim()
            .is_empty()
    );
    assert!(
        err(&o).contains("link"),
        "links are skipped and said so: {}",
        err(&o)
    );
}

#[test]
fn add_skips_files_over_the_size_limit_and_says_so() {
    let home = tempfile::tempdir().unwrap();
    let notes = tempfile::tempdir().unwrap();
    write(&notes.path().join("small.txt"), "small");
    write(&notes.path().join("big.txt"), &"word ".repeat(300));
    let o = run(
        home.path(),
        &["add", notes.path().to_str().unwrap(), "--max-bytes", "1000"],
    );
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(out(&run(home.path(), &["list"])).lines().count(), 1);
    assert!(err(&o).contains("too large"), "{}", err(&o));
}

#[test]
fn add_can_choose_the_collection_and_extensions() {
    let home = tempfile::tempdir().unwrap();
    let notes = tempfile::tempdir().unwrap();
    write(&notes.path().join("a.rs"), "fn main() {}");
    write(&notes.path().join("b.txt"), "plain");
    let o = run(
        home.path(),
        &[
            "add",
            notes.path().to_str().unwrap(),
            "--collection",
            "code",
            "--ext",
            "rs",
        ],
    );
    assert!(o.status.success(), "{}", err(&o));
    let list = out(&run(home.path(), &["list", "--collection", "code"]));
    assert_eq!(list.lines().count(), 1, "{list}");
    assert!(list.contains("code/"), "{list}");
}

#[test]
fn a_new_home_zeroes_freed_bytes_and_forget_says_what_that_does_and_does_not_cover() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "erase this sentence");
    let info = out(&run(home.path(), &["info"]));
    assert!(
        info.contains("forget: erased from the store files (freed bytes are zeroed)"),
        "{info}"
    );
    let f = run(home.path(), &["forget", &id]);
    assert!(f.status.success(), "{}", err(&f));
    let said = format!("{}{}", out(&f), err(&f)).to_lowercase();
    assert!(said.contains("erased from the store files"), "{said}");
    assert!(
        said.contains("backups") || said.contains("copies"),
        "the limits are stated: {said}"
    );
    // And the raw store files no longer hold the text.
    let mut all = Vec::new();
    for e in std::fs::read_dir(home.path()).unwrap() {
        all.extend(std::fs::read(e.unwrap().path()).unwrap_or_default());
    }
    assert!(
        !all.windows(19).any(|w| w == b"erase this sentence"),
        "the sentence is still in a file"
    );
}

#[test]
fn a_forget_through_mcp_erases_the_text_and_its_index_terms_from_the_files_too() {
    forget_through_mcp_on("sqlite-secure");
}

fn forget_through_mcp_on(backend: &str) {
    let home = tempfile::tempdir().unwrap();
    put(home.path(), "an ordinary note to create the store");
    std::fs::write(
        home.path().join("backend"),
        format!(
            "{backend}
"
        ),
    )
    .unwrap();
    let mut s = Session::start(home.path(), &["--allow-write", "notes"]);
    let text = "zqxmcpmarker unique words for the agent to write";
    let put = s.call(
        "sageant_put",
        json!({"collection": "notes", "kind": "note", "content": text}),
    );
    let body: Value =
        serde_json::from_str(put["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let id = body["id"].as_str().unwrap().to_owned();
    let raw = || {
        let mut all = Vec::new();
        for e in std::fs::read_dir(home.path()).unwrap() {
            all.extend(std::fs::read(e.unwrap().path()).unwrap_or_default());
        }
        all
    };
    let has = |bytes: &[u8]| bytes.windows(12).any(|w| w == b"zqxmcpmarker");
    assert!(
        has(&raw()),
        "{backend}: control: the marker is in the files before the forget"
    );
    let f = s.call("sageant_forget", json!({"id": id, "reason": "test"}));
    assert_ne!(f["result"]["isError"], json!(true), "{f}");
    drop(s);
    assert!(
        !has(&raw()),
        "{backend}: the text or its index terms are still in a store file after a forget through MCP"
    );
}

// ---- kill tests for the row 4 / D mutation run (docs/MUTATION.md, run 4) ----
// These were written after the run named the surviving mutants, so there was no red state; the recorded rerun of just
// those mutants is the evidence they are now caught.

#[test]
fn the_default_home_comes_from_the_platform_data_directory_when_nothing_is_set() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().to_str().unwrap().to_owned();
    let o = Command::new(env!("CARGO_BIN_EXE_sageant"))
        .arg("where")
        .env_remove("SAGEANT_HOME")
        .env("HOME", &base)
        .env("XDG_DATA_HOME", &base)
        .env("LOCALAPPDATA", &base)
        .env("APPDATA", &base)
        .env("USERPROFILE", &base)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", err(&o));
    let shown = out(&o);
    let shown = shown.trim();
    assert!(shown.starts_with(&base), "{shown} should be under {base}");
    assert!(shown.ends_with("sageant"), "{shown}");
    // With the variables empty there is nowhere to put it, and the error says how to choose a home.
    let none = Command::new(env!("CARGO_BIN_EXE_sageant"))
        .arg("where")
        .env_remove("SAGEANT_HOME")
        .env("HOME", "")
        .env("XDG_DATA_HOME", "")
        .env("LOCALAPPDATA", "")
        .env("APPDATA", "")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(none.status.code(), Some(1));
    assert!(err(&none).contains("SAGEANT_HOME"), "{}", err(&none));
}

#[test]
fn a_listing_cuts_a_long_text_after_sixty_characters_and_only_then() {
    let home = tempfile::tempdir().unwrap();
    let sixty = "a".repeat(60);
    let sixty_one = format!("{sixty}b");
    let id60 = put(home.path(), &sixty);
    let id61 = put(home.path(), &sixty_one);
    let list = out(&run(home.path(), &["list"]));
    let text_of = |id: &str| {
        list.lines()
            .find(|l| l.starts_with(id))
            .and_then(|l| l.split("v1  ").last())
            .unwrap_or("")
            .to_owned()
    };
    assert_eq!(
        text_of(&id60),
        sixty,
        "sixty characters are shown whole:
{list}"
    );
    assert_eq!(
        text_of(&id61),
        format!("{sixty}..."),
        "sixty-one are cut:
{list}"
    );
}

#[test]
fn an_old_format_index_is_rebuilt_once_and_the_old_file_is_deleted() {
    let home = tempfile::tempdir().unwrap();
    put(home.path(), "owls hunt at night");
    put(home.path(), "owls and moles");
    // Stand in for a home written by 0.3.19 and earlier: an `index.db` beside the store and no `index2.db`.
    std::fs::remove_file(home.path().join("index2.db")).unwrap();
    std::fs::write(home.path().join("index.db"), b"old format, never opened").unwrap();
    let r = run(home.path(), &["search", "owls"]);
    assert!(r.status.success(), "{}", err(&r));
    assert_eq!(out(&r).lines().count(), 2, "{}", out(&r));
    assert!(
        err(&r).contains("rebuilding the search index"),
        "{}",
        err(&r)
    );
    assert!(
        !home.path().join("index.db").exists(),
        "the old index must be gone"
    );
    assert!(home.path().join("index2.db").exists());
    // The second open does not rebuild or say anything.
    let again = run(home.path(), &["search", "owls"]);
    assert_eq!(out(&again), out(&r));
    assert!(!err(&again).contains("rebuilding"), "{}", err(&again));
}

#[test]
fn a_chunk_forgotten_after_the_upgrade_leaves_no_old_index_behind_to_keep_its_terms() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "zebrafinch secret sentence");
    std::fs::remove_file(home.path().join("index2.db")).unwrap();
    std::fs::write(home.path().join("index.db"), b"old").unwrap();
    assert!(run(home.path(), &["forget", &id[..8]]).status.success());
    assert!(!home.path().join("index.db").exists());
    let files: Vec<u8> = std::fs::read_dir(home.path())
        .unwrap()
        .flat_map(|e| std::fs::read(e.unwrap().path()).unwrap_or_default())
        .collect();
    assert!(
        !files.windows(9).any(|w| w == b"zebrafinc"),
        "the forgotten text is still in a file under the home"
    );
}

#[test]
fn a_store_with_no_index_file_at_all_is_indexed_on_the_first_command_not_only_by_a_search() {
    let home = tempfile::tempdir().unwrap();
    put(home.path(), "owls hunt at night");
    std::fs::remove_file(home.path().join("index2.db")).unwrap();
    // A `put` is the first command: it must rebuild the old chunks too, or a later search would miss them.
    put(home.path(), "owls and moles");
    let r = run(home.path(), &["search", "owls"]);
    assert_eq!(out(&r).lines().count(), 2, "{}", out(&r));
}

#[test]
fn an_old_index_beside_a_new_one_means_the_new_one_may_be_half_built_so_it_is_rebuilt() {
    let home = tempfile::tempdir().unwrap();
    put(home.path(), "owls hunt at night");
    // A crash after the new index was started but before the old file was deleted leaves both; the new one is not trusted.
    std::fs::write(home.path().join("index.db"), b"old").unwrap();
    let id2 = put(home.path(), "owls and moles");
    assert!(!home.path().join("index.db").exists());
    let r = run(home.path(), &["search", "owls"]);
    assert_eq!(out(&r).lines().count(), 2, "{}", out(&r));
    assert!(out(&r).contains(&id2), "{}", out(&r));
}

#[test]
fn reindex_reports_how_many_versions_it_indexed_and_search_heals_a_missing_index() {
    let home = tempfile::tempdir().unwrap();
    put(home.path(), "one searchable note");
    put(home.path(), "two searchable notes");
    put(home.path(), "three searchable notes");
    let r = run(home.path(), &["reindex"]);
    assert!(r.status.success(), "{}", err(&r));
    assert!(out(&r).contains("indexed 3 chunk versions"), "{}", out(&r));
    // No index at all: a search rebuilds it from the store.
    std::fs::remove_file(home.path().join("index2.db")).unwrap();
    assert_eq!(
        out(&run(home.path(), &["search", "searchable"]))
            .lines()
            .count(),
        3
    );
    // An empty store has nothing to rebuild and finds nothing (and is not an error).
    let empty = tempfile::tempdir().unwrap();
    let none = run(empty.path(), &["search", "anything"]);
    assert!(none.status.success(), "{}", err(&none));
    assert!(out(&none).trim().is_empty());
    let zero = run(empty.path(), &["reindex"]);
    assert!(
        out(&zero).contains("indexed 0 chunk versions"),
        "{}",
        out(&zero)
    );
}

#[test]
fn only_archived_chunks_are_marked_archived_in_a_full_listing() {
    let home = tempfile::tempdir().unwrap();
    let kept = put(home.path(), "a kept note");
    let gone = put(home.path(), "an archived note");
    assert!(run(home.path(), &["archive", &gone]).status.success());
    let list = out(&run(home.path(), &["list", "--all"]));
    let line = |id: &str| list.lines().find(|l| l.contains(id)).unwrap().to_owned();
    assert!(line(&gone).contains("[archived]"), "{list}");
    assert!(!line(&kept).contains("[archived]"), "{list}");
}

#[test]
fn every_origin_survives_an_export_and_import() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let mut records = vec!["{\"sageant_export\":1}".to_owned()];
    let mut ids = Vec::new();
    for (i, origin) in ["User", "Tool", "Web", "Agent", "Model"].iter().enumerate() {
        let text = format!("note number {i} from {origin}");
        let src = tempfile::tempdir().unwrap();
        let id = put(src.path(), &text);
        ids.push((id.clone(), *origin));
        records.push(
            serde_json::json!({"type":"chunk","id":id,"version":1,"collection":"notes","kind":"note","content":text,"origin":origin,"source":"s","status":"Active","created_at":i + 1})
                .to_string(),
        );
    }
    let file = a.path().join("origins.jsonl");
    std::fs::write(&file, records.join("\n")).unwrap();
    let imp = run(b.path(), &["import", file.to_str().unwrap()]);
    assert!(imp.status.success(), "{}", err(&imp));
    assert!(
        err(&imp).contains("imported 5 chunks (5 versions), 0 links; skipped 0"),
        "{}",
        err(&imp)
    );
    for (id, origin) in ids {
        let shown = out(&run(b.path(), &["get", &id[..8]]));
        assert!(
            shown.contains(&format!("origin: {origin}")),
            "{origin}:\n{shown}"
        );
    }
}

#[test]
fn import_and_export_report_exact_counts_and_a_second_import_counts_what_it_skips() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let one = put(a.path(), "first exported note");
    let two = put(a.path(), "second exported note");
    assert!(
        run(a.path(), &["link", &one, "Related", &two])
            .status
            .success()
    );
    let ex = run(
        a.path(),
        &[
            "export",
            "--out",
            a.path().join("e.jsonl").to_str().unwrap(),
        ],
    );
    assert!(
        err(&ex).contains("exported 3 records"),
        "2 chunks and 1 link: {}",
        err(&ex)
    );
    let file = a.path().join("e.jsonl");
    let first = run(b.path(), &["import", file.to_str().unwrap()]);
    assert!(
        err(&first).contains("imported 2 chunks (2 versions), 1 links; skipped 0"),
        "{}",
        err(&first)
    );
    let again = run(b.path(), &["import", file.to_str().unwrap()]);
    assert!(
        err(&again).contains("imported 0 chunks (0 versions), 0 links; skipped 3"),
        "{}",
        err(&again)
    );
}

#[test]
fn add_reports_exact_counts_for_each_kind_of_skip() {
    let home = tempfile::tempdir().unwrap();
    let notes = tempfile::tempdir().unwrap();
    write(&notes.path().join("one.txt"), "first note");
    write(&notes.path().join("sub/two.md"), "second note");
    write(&notes.path().join("big.txt"), &"word ".repeat(300));
    write(&notes.path().join("empty.txt"), "   ");
    write(&notes.path().join("skip.rs"), "fn main() {}");
    std::fs::write(notes.path().join("bad.txt"), [0xff, 0xfe]).unwrap();
    let first = run(
        home.path(),
        &["add", notes.path().to_str().unwrap(), "--max-bytes", "1000"],
    );
    assert!(first.status.success(), "{}", err(&first));
    assert!(
        err(&first).contains("added 2 (0 already present); skipped: 0 links, 0 outside the folder, 1 too large, 1 unreadable, 2 other files"),
        "{}",
        err(&first)
    );
    let again = run(
        home.path(),
        &["add", notes.path().to_str().unwrap(), "--max-bytes", "1000"],
    );
    assert!(
        err(&again).contains("added 0 (2 already present)"),
        "{}",
        err(&again)
    );
    // A file of exactly the limit is taken; one byte over is not.
    let edge = tempfile::tempdir().unwrap();
    write(&edge.path().join("exact.txt"), &"x".repeat(10));
    write(&edge.path().join("over.txt"), &"y".repeat(11));
    let o = run(
        home.path(),
        &["add", edge.path().to_str().unwrap(), "--max-bytes", "10"],
    );
    assert!(
        err(&o).contains("added 1 ") && err(&o).contains("1 too large"),
        "{}",
        err(&o)
    );
}

#[cfg(unix)]
#[test]
fn add_counts_a_skipped_link() {
    let home = tempfile::tempdir().unwrap();
    let notes = tempfile::tempdir().unwrap();
    write(&notes.path().join("a.txt"), "note");
    std::os::unix::fs::symlink(notes.path().join("a.txt"), notes.path().join("ln.txt")).unwrap();
    let o = run(home.path(), &["add", notes.path().to_str().unwrap()]);
    assert!(err(&o).contains("1 links"), "{}", err(&o));
}

#[test]
fn a_write_is_attributed_to_the_user_named_by_the_environment() {
    use persistant::registry::Endpoint;
    use sageant_persistant::PersistStore;
    let actor_for = |user: &str, username: &str| {
        let home = tempfile::tempdir().unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_sageant"))
            .args(["put", "who wrote this"])
            .env("SAGEANT_HOME", home.path())
            .env("USER", user)
            .env("USERNAME", username)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", err(&o));
        let backend = std::fs::read_to_string(home.path().join("backend")).unwrap();
        let store = PersistStore::open(
            backend.trim(),
            &Endpoint::Path(home.path().join("store.db")),
        )
        .unwrap();
        let log = store.audit().unwrap();
        log[0].actor().to_owned()
    };
    assert_eq!(actor_for("alice", "bob"), "cli/alice");
    assert_eq!(actor_for("", "bob"), "cli/bob");
    assert_eq!(actor_for("", ""), "cli/user");
}

#[test]
fn maintain_dry_run_shows_the_plan_and_changes_nothing_then_maintain_archives_all_but_the_pinned() {
    let home = tempfile::tempdir().unwrap();
    let keep = put(home.path(), "aaaaaaaaaaaaaaaaaaaa"); // 20 bytes, pinned
    let old = put(home.path(), "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"); // 30 bytes
    let new = put(home.path(), "cccccccccccccccccccccccccccccc"); // 30 bytes: 80 of 100 is over the mark
    let none = run(home.path(), &["maintain"]);
    assert!(none.status.success(), "{}", err(&none));
    assert!(
        out(&none).contains("no collection has a budget"),
        "{}",
        out(&none)
    );

    assert!(
        run(home.path(), &["budget", "notes", "100"])
            .status
            .success()
    );
    let pinned = run(home.path(), &["pin", &keep[..10]]);
    assert!(pinned.status.success(), "{}", err(&pinned));
    assert_eq!(
        out(&run(home.path(), &["budget"])).trim(),
        "notes  100 bytes"
    );

    let dry = out(&run(home.path(), &["maintain", "--dry-run"]));
    assert!(
        dry.contains("80 of 100 bytes") && dry.contains("pressured"),
        "{dry}"
    );
    assert!(dry.contains("would archive 1"), "{dry}");
    assert!(!dry.contains(&keep), "{dry}");
    assert_eq!(
        out(&run(home.path(), &["list"])).lines().count(),
        3,
        "dry run wrote"
    );

    let done = run(home.path(), &["maintain", "--collection", "notes"]);
    assert!(done.status.success(), "{}", err(&done));
    assert!(out(&done).contains("archived 1"), "{}", out(&done));
    let list = out(&run(home.path(), &["list"]));
    assert_eq!(list.lines().count(), 2, "{list}");
    assert!(list.contains(&keep), "{list}");
    let gone = if list.contains(&old) { &new } else { &old };
    assert!(out(&run(home.path(), &["get", gone])).contains("status: Archived"));

    assert!(run(home.path(), &["unpin", &keep]).status.success());
    assert!(
        run(home.path(), &["budget", "notes", "--clear"])
            .status
            .success()
    );
    assert_eq!(out(&run(home.path(), &["budget"])), "");
}

#[test]
fn a_pin_over_half_the_budget_is_refused_and_so_is_a_zero_budget() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "aaaaaaaaaaaaaaaaaaaa");
    assert!(
        run(home.path(), &["budget", "notes", "30"])
            .status
            .success()
    );
    let o = run(home.path(), &["pin", &id]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("half the budget"), "{}", err(&o));
    let o = run(home.path(), &["budget", "notes", "0"]);
    assert_eq!(o.status.code(), Some(1));
    let o = run(home.path(), &["budget", "notes"]);
    assert_ne!(
        o.status.code(),
        Some(0),
        "a collection without a size is not a command"
    );
}

#[test]
fn unpin_lets_maintain_archive_the_chunk_again_and_the_report_names_the_regime() {
    let home = tempfile::tempdir().unwrap();
    let big = put(home.path(), "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"); // 30 bytes
    assert!(
        run(home.path(), &["budget", "notes", "100"])
            .status
            .success()
    );
    assert!(out(&run(home.path(), &["maintain", "--dry-run"])).contains("(comfortable)"));
    assert!(run(home.path(), &["pin", &big]).status.success());
    put(home.path(), "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"); // 44: 74
    put(home.path(), "cccccccccccccccccccccccccccccccccccccccccccc"); // 44: 118
    let pinned = out(&run(home.path(), &["maintain", "--dry-run"]));
    assert!(
        pinned.contains("(emergency)") && !pinned.contains(&big),
        "{pinned}"
    );
    assert!(run(home.path(), &["unpin", &big]).status.success());
    let unpinned = out(&run(home.path(), &["maintain", "--dry-run"]));
    assert!(unpinned.contains(&big), "{unpinned}");
}

// ---- trust display (X3) ----

fn put_from(home: &std::path::Path, text: &str, source: &str) -> String {
    let o = run(home, &["put", text, "--source", source]);
    assert!(o.status.success(), "{}", err(&o));
    out(&o).trim().to_owned()
}

#[test]
fn trust_shows_a_level_with_its_reasons_and_writes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let claim = put_from(home.path(), "the claim", "me");
    let t = run(home.path(), &["trust", &claim]);
    assert!(t.status.success(), "{}", err(&t));
    let text = out(&t);
    // The owner's own note starts at the day-one prior: unproven, never higher.
    assert!(text.contains("level: unproven"), "{text}");
    assert!(text.contains("configured day-one prior"), "{text}");
    assert!(text.contains("0 independent supporter(s)"), "{text}");
    // A plain `trust` stores nothing: `get` has no trust line afterwards.
    assert!(!out(&run(home.path(), &["get", &claim])).contains("trust:"));
}

#[test]
fn independent_corroboration_raises_the_level_and_the_same_source_counts_once() {
    let home = tempfile::tempdir().unwrap();
    let claim = put_from(home.path(), "the claim", "me");
    let a = put_from(home.path(), "support a", "paper-a");
    let a2 = put_from(home.path(), "support a again", "paper-a");
    for s in [&a, &a2] {
        assert!(
            run(home.path(), &["link", &claim, "CorroboratedBy", s])
                .status
                .success()
        );
    }
    let text = out(&run(home.path(), &["trust", &claim]));
    assert!(text.contains("level: corroborated"), "{text}");
    assert!(text.contains("1 independent supporter(s)"), "{text}");
    // Support from the claim's own source counts nothing.
    let own = put_from(home.path(), "me again", "me");
    assert!(
        run(home.path(), &["link", &claim, "CorroboratedBy", &own])
            .status
            .success()
    );
    let text = out(&run(home.path(), &["trust", &claim]));
    assert!(text.contains("1 independent supporter(s)"), "{text}");
    assert!(text.contains("own source"), "{text}");
}

#[test]
fn trust_save_stores_the_snapshot_and_get_then_shows_it() {
    let home = tempfile::tempdir().unwrap();
    let claim = put_from(home.path(), "the claim", "me");
    let o = run(home.path(), &["trust", "--save", &claim]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("level: unproven"));
    let got = out(&run(home.path(), &["get", &claim]));
    assert!(got.contains("trust: unproven"), "{got}");
    // Forgetting removes it with the chunk.
    assert!(run(home.path(), &["forget", &claim]).status.success());
    assert!(!run(home.path(), &["trust", &claim]).status.success());
}

#[test]
fn trust_of_an_unknown_chunk_fails_cleanly() {
    let home = tempfile::tempdir().unwrap();
    put_from(home.path(), "something", "me");
    let o = run(home.path(), &["trust", "ffffffff"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(!err(&o).is_empty());
}

// ---- sharing by reference (X5): membership, not visibility ----

fn put_in(home: &std::path::Path, text: &str, collection: &str) -> String {
    let o = run(home, &["put", text, "--collection", collection]);
    assert!(o.status.success(), "{}", err(&o));
    out(&o).trim().to_owned()
}

#[test]
fn share_lists_a_chunk_in_another_collection_without_copying_it() {
    let home = tempfile::tempdir().unwrap();
    let mine = put_in(home.path(), "my private-ish note", "notes");
    put_in(home.path(), "the team's note", "team");
    let o = run(home.path(), &["share", &mine, "team"]);
    assert!(o.status.success(), "{}", err(&o));
    let team = out(&run(home.path(), &["list", "--collection", "team"]));
    assert_eq!(team.lines().count(), 2, "{team}");
    let shared: Vec<_> = team.lines().filter(|l| l.contains(&mine)).collect();
    assert_eq!(shared.len(), 1, "{team}");
    assert!(shared[0].contains("[shared from notes]"), "{team}");
    // It is still one chunk: listing everything shows it once, in its home collection.
    let all = out(&run(home.path(), &["list"]));
    assert_eq!(
        all.lines().filter(|l| l.contains(&mine)).count(),
        1,
        "{all}"
    );
    assert!(!all.contains("[shared"), "{all}");
    // And `get` says where it is also listed.
    assert!(out(&run(home.path(), &["get", &mine])).contains("shared into: team"));
}

#[test]
fn unshare_and_refusals_and_forget_keep_membership_honest() {
    let home = tempfile::tempdir().unwrap();
    let mine = put_in(home.path(), "a note", "notes");
    put_in(home.path(), "team note", "team");
    // Refusals: a collection nothing is in, the chunk's own collection, an unknown chunk.
    for args in [
        vec!["share", &mine, "nowhere"],
        vec!["share", &mine, "notes"],
        vec!["share", "ffffffff", "team"],
    ] {
        let o = run(home.path(), &args);
        assert_eq!(o.status.code(), Some(1), "{args:?}: {}", err(&o));
        assert!(!err(&o).is_empty());
    }
    assert_eq!(
        out(&run(home.path(), &["list", "--collection", "team"]))
            .lines()
            .count(),
        1
    );
    assert!(
        run(home.path(), &["share", &mine, "team", "--pin", "1"])
            .status
            .success()
    );
    assert!(
        !run(home.path(), &["share", &mine, "team"]).status.success(),
        "twice is refused"
    );
    assert!(
        run(home.path(), &["unshare", &mine, "team"])
            .status
            .success()
    );
    assert_eq!(
        out(&run(home.path(), &["list", "--collection", "team"]))
            .lines()
            .count(),
        1
    );
    assert!(
        !run(home.path(), &["unshare", &mine, "team"])
            .status
            .success()
    );
    // Forgetting the chunk removes its membership.
    assert!(run(home.path(), &["share", &mine, "team"]).status.success());
    assert!(run(home.path(), &["forget", &mine]).status.success());
    assert_eq!(
        out(&run(home.path(), &["list", "--collection", "team"]))
            .lines()
            .count(),
        1
    );
}

#[test]
fn search_in_a_collection_finds_what_is_shared_into_it_at_the_shown_version() {
    let home = tempfile::tempdir().unwrap();
    let mine = put_in(home.path(), "zebrafish husbandry notes", "notes");
    put_in(home.path(), "team standup agenda", "team");
    let hits = |q: &str, c: &str| out(&run(home.path(), &["search", q, "--collection", c]));
    assert!(
        hits("zebrafish", "team").trim().is_empty(),
        "not shared yet"
    );
    assert!(
        hits("zebrafish", "notes").contains(&mine),
        "positive control: home collection"
    );
    assert!(run(home.path(), &["share", &mine, "team"]).status.success());
    let shared = hits("zebrafish", "team");
    assert!(shared.contains(&mine), "{shared}");
    assert!(shared.contains("[shared from notes]"), "{shared}");
    assert!(
        hits("standup", "team").contains("standup"),
        "its own chunks still found"
    );
    assert!(!hits("standup", "team").contains("[shared"));
    // Without --collection nothing changes: one hit, unmarked.
    let all = out(&run(home.path(), &["search", "zebrafish"]));
    assert_eq!(all.lines().count(), 1, "{all}");
    assert!(!all.contains("[shared"));
    // Unshared, it is gone from the team search again.
    assert!(
        run(home.path(), &["unshare", &mine, "team"])
            .status
            .success()
    );
    assert!(hits("zebrafish", "team").trim().is_empty());
}

#[test]
fn search_rebuilds_an_index_that_exists_but_is_empty_while_the_store_is_not() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let id = put_in(a.path(), "lemur field notes", "notes");
    // Home b gets an empty index (a search on an empty store), then a's store: store full, index empty.
    let o = run(b.path(), &["search", "lemur"]);
    assert!(
        o.status.success() && out(&o).trim().is_empty(),
        "{}",
        err(&o)
    );
    assert!(
        b.path().join("index2.db").exists(),
        "the empty index exists"
    );
    for e in std::fs::read_dir(a.path()).unwrap() {
        let p = e.unwrap().path();
        if p.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("store.db")
        {
            std::fs::copy(&p, b.path().join(p.file_name().unwrap())).unwrap();
        }
    }
    assert!(out(&run(b.path(), &["search", "lemur"])).contains(&id));
    // And a store with nothing in it is not "rebuilt" into hits that are not there.
    let c = tempfile::tempdir().unwrap();
    assert!(out(&run(c.path(), &["search", "lemur"])).trim().is_empty());
}

#[test]
fn export_and_import_carry_shares_and_a_file_with_shares_says_version_2() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mine = put_in(a.path(), "owl field notes", "notes");
    let theirs = put_in(a.path(), "team standup", "team");
    // No shares: the file is still version 1, so older importers keep working with it.
    assert_eq!(
        export(a.path()).lines().next().unwrap(),
        "{\"sageant_export\":1}"
    );
    assert!(
        run(a.path(), &["share", &mine, "team", "--pin", "1"])
            .status
            .success()
    );
    let dump = export(a.path());
    assert_eq!(
        dump.lines().next().unwrap(),
        "{\"sageant_export\":2}",
        "{dump}"
    );
    let share_lines: Vec<_> = dump
        .lines()
        .filter(|l| l.contains("\"type\":\"share\""))
        .collect();
    assert_eq!(share_lines.len(), 1, "{dump}");
    assert!(
        share_lines[0].contains("\"collection\":\"team\"") && share_lines[0].contains("\"pin\":1")
    );
    let file = a.path().join("dump.jsonl");
    std::fs::write(&file, &dump).unwrap();
    let imp = run(b.path(), &["import", file.to_str().unwrap()]);
    assert!(imp.status.success(), "{}", err(&imp));
    assert!(err(&imp).contains("1 shares"), "{}", err(&imp));
    let team = out(&run(b.path(), &["list", "--collection", "team"]));
    assert!(
        team.contains(&theirs) && team.contains(&mine) && team.contains("[shared from notes]"),
        "{team}"
    );
    // Importing again is idempotent: the share is skipped, not duplicated.
    let again = run(b.path(), &["import", file.to_str().unwrap()]);
    assert!(
        again.status.success() && err(&again).contains("0 shares"),
        "{}",
        err(&again)
    );
    // Two chunk versions and the one share were already there: exactly three skipped.
    assert!(err(&again).contains("skipped 3 "), "{}", err(&again));
    assert_eq!(
        out(&run(b.path(), &["list", "--collection", "team"]))
            .lines()
            .count(),
        2
    );
}

#[test]
fn an_export_from_a_newer_sageant_and_a_share_in_a_version_1_file_are_refused_whole() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("f.jsonl");
    std::fs::write(&file, "{\"sageant_export\":3}\n").unwrap();
    let o = run(home.path(), &["import", file.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(err(&o).contains("newer"), "{}", err(&o));
    let id = sageant::sha256_hex(b"x");
    std::fs::write(
        &file,
        format!("{{\"sageant_export\":1}}\n{{\"type\":\"share\",\"collection\":\"team\",\"chunk\":\"{id}\",\"pin\":null,\"created_at\":1}}\n"),
    )
    .unwrap();
    let o = run(home.path(), &["import", file.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        err(&o).contains("line 2") && err(&o).contains("version 2"),
        "{}",
        err(&o)
    );
}

#[test]
fn an_archived_chunk_shared_into_a_collection_is_listed_there_only_with_all() {
    let home = tempfile::tempdir().unwrap();
    let mine = put_in(home.path(), "an archived owl note", "notes");
    put_in(home.path(), "team note", "team");
    assert!(run(home.path(), &["share", &mine, "team"]).status.success());
    assert!(run(home.path(), &["archive", &mine]).status.success());
    let plain = out(&run(home.path(), &["list", "--collection", "team"]));
    assert!(
        !plain.contains(&mine),
        "an archived shared chunk is hidden by default: {plain}"
    );
    let all = out(&run(
        home.path(),
        &["list", "--collection", "team", "--all"],
    ));
    assert!(
        all.contains(&mine) && all.contains("[shared from notes]"),
        "{all}"
    );
}

#[test]
fn add_counts_a_file_whose_text_is_not_nfc_as_unreadable_and_adds_the_others() {
    let home = tempfile::tempdir().unwrap();
    let notes = tempfile::tempdir().unwrap();
    write(&notes.path().join("fine.txt"), "an ordinary note");
    // "e" followed by a combining acute accent: valid UTF-8 but not normalised, which a store refuses.
    write(&notes.path().join("decomposed.txt"), "cafe\u{301} notes");
    let o = run(home.path(), &["add", notes.path().to_str().unwrap()]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(
        err(&o).contains("added 1 (0 already present); skipped: 0 links, 0 outside the folder, 0 too large, 1 unreadable, 0 other files"),
        "{}",
        err(&o)
    );
}

#[test]
fn readme_trust_example_prints_what_the_readme_shows() {
    let home = tempfile::tempdir().unwrap();
    // `put` prints only the id on stdout; where it was stored goes to stderr.
    let o = run(
        home.path(),
        &["put", "water boils at 100 C", "--source", "me"],
    );
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(err(&o).trim(), "stored in notes (version 1)");
    let claim = out(&o).trim().to_owned();
    let textbook = put_from(home.path(), "a textbook says so", "textbook");

    let before = out(&run(home.path(), &["trust", &claim]));
    assert_eq!(
        before,
        "level: unproven\n\
         independent supporters: 0, independent contradictions: 0\n\
         - source has the owner's configured day-one prior\n\
         - 0 independent supporter(s), 0 independent contradiction(s)\n"
    );
    let l = run(home.path(), &["link", &claim, "CorroboratedBy", &textbook]);
    assert!(l.status.success() && out(&l).is_empty(), "{}", err(&l));
    let after = out(&run(home.path(), &["trust", &claim]));
    assert_eq!(
        after,
        "level: corroborated\n\
         independent supporters: 1, independent contradictions: 0\n\
         - source has the owner's configured day-one prior\n\
         - 1 independent supporter(s), 0 independent contradiction(s)\n"
    );
}

// ---- putting text that is already stored ----

#[test]
fn putting_the_same_text_twice_says_it_is_already_stored_and_succeeds() {
    let home = tempfile::tempdir().unwrap();
    let first = run(home.path(), &["put", "owls hunt at night"]);
    assert!(first.status.success(), "{}", err(&first));
    let id = out(&first).trim().to_owned();

    let again = run(home.path(), &["put", "owls hunt at night"]);
    // The same content address, so the put is idempotent: exit 0, the same id on stdout.
    assert!(again.status.success(), "{}", err(&again));
    assert_eq!(out(&again).trim(), id);
    let e = err(&again);
    assert!(
        e.trim() == format!("already stored as {id} in notes (version 1)"),
        "{e}"
    );
    // The old, internal-sounding message is gone.
    assert!(
        !e.contains("conflict") && !e.contains("expected version"),
        "{e}"
    );
}

#[test]
fn putting_stored_text_again_with_another_source_keeps_the_first_and_says_so() {
    let home = tempfile::tempdir().unwrap();
    let id = put_from(home.path(), "water boils at 100 C", "first-source");
    let again = run(
        home.path(),
        &["put", "water boils at 100 C", "--source", "second-source"],
    );
    assert!(again.status.success(), "{}", err(&again));
    assert_eq!(out(&again).trim(), id);
    assert!(err(&again).contains("already stored as"), "{}", err(&again));
    let got = out(&run(home.path(), &["get", &id]));
    assert!(
        got.contains("first-source") && !got.contains("second-source"),
        "{got}"
    );
}

#[test]
fn different_text_or_collection_is_a_new_chunk_not_a_repeat() {
    let home = tempfile::tempdir().unwrap();
    let a = put(home.path(), "one text");
    let b = put(home.path(), "another text");
    assert_ne!(a, b);
    // The same text in another collection has another id, so it is stored, not reported as present.
    let o = run(home.path(), &["put", "one text", "--collection", "other"]);
    assert!(o.status.success(), "{}", err(&o));
    assert_ne!(out(&o).trim(), a);
    assert!(
        err(&o).contains("stored in other (version 1)"),
        "{}",
        err(&o)
    );
}

// ---- README claim: `--home <DIR>` is accepted by every command ----

#[test]
fn home_is_accepted_after_every_command_the_readme_lists() {
    let home = tempfile::tempdir().unwrap();
    let readme =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).unwrap();
    // The command list is the README's own sentence: "`sageant --help` lists the commands: `put get list ...`".
    let start = readme
        .find("lists the commands: `")
        .expect("README lists the commands")
        + "lists the commands: `".len();
    let list = &readme[start..];
    let list = &list[..list
        .find("`.")
        .expect("the list ends with a backtick and a full stop")];
    let commands: Vec<&str> = list.split_whitespace().collect();
    assert!(commands.len() >= 20, "{commands:?}");
    for cmd in commands {
        // `--help` is the cheapest way to make clap parse the arguments without running the command.
        let o = Command::new(env!("CARGO_BIN_EXE_sageant"))
            .args([cmd, "--home"])
            .arg(home.path())
            .arg("--help")
            .env_remove("SAGEANT_HOME")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(o.status.success(), "`{cmd} --home DIR --help`: {}", err(&o));
    }
}

#[test]
fn home_moves_the_store_when_the_environment_variable_is_not_set() {
    let home = tempfile::tempdir().unwrap();
    let put = Command::new(env!("CARGO_BIN_EXE_sageant"))
        .args(["--home"])
        .arg(home.path())
        .args(["put", "kept under --home"])
        .env_remove("SAGEANT_HOME")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(put.status.success(), "{}", err(&put));
    let id = out(&put).trim().to_owned();
    // A second run with `--home` after the command finds it; a run with SAGEANT_HOME pointing there does too.
    let got = run(home.path(), &["get", &id]);
    assert!(out(&got).contains("kept under --home"), "{}", out(&got));
}

// ---- README claims: `share` into a collection nothing is in says so; the first `--save` raises the format marker ----

#[test]
fn sharing_into_a_collection_nothing_is_in_names_that_collection_not_the_chunk() {
    let home = tempfile::tempdir().unwrap();
    let mine = put_in(home.path(), "a note", "notes");
    let o = run(home.path(), &["share", &mine, "nowhere"]);
    assert_eq!(o.status.code(), Some(1));
    let e = err(&o);
    assert!(e.contains("nowhere"), "names the collection: {e}");
    assert!(
        !e.contains("no such chunk"),
        "does not blame the chunk: {e}"
    );
    // An unknown chunk still names the id it could not find, not a collection.
    let o = run(home.path(), &["share", "ffffffff", "notes"]);
    assert!(
        err(&o).contains("no chunk starts with \"ffffffff\""),
        "{}",
        err(&o)
    );
}

fn format_marker(home: &std::path::Path) -> Option<u32> {
    let (store, _) = sageant_persistant::PersistStore::open_chosen(
        &persistant::registry::Endpoint::Path(home.join("store.db")),
    )
    .unwrap();
    store.store_format().unwrap()
}

#[test]
fn the_first_trust_save_raises_the_store_format_marker_to_two() {
    let home = tempfile::tempdir().unwrap();
    let claim = put_from(home.path(), "the claim", "me");
    assert_eq!(format_marker(home.path()), Some(1));
    let o = run(home.path(), &["trust", &claim]); // without --save nothing is stored
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(format_marker(home.path()), Some(1));
    let o = run(home.path(), &["trust", "--save", &claim]);
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(format_marker(home.path()), Some(2));
}

/// `get --version N` shows that version, not the current one; a version that does not exist is refused.
#[test]
fn get_with_a_version_shows_that_version_and_not_the_current_one() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let id = put(a.path(), "version one");
    let dump = format!(
        "{{\"sageant_export\":1}}\n{}",
        [
            serde_json::json!({"type":"chunk","id":id,"version":1,"collection":"notes","kind":"note","content":"version one","origin":"User","source":"cli","status":"Active","created_at":1}),
            serde_json::json!({"type":"chunk","id":id,"version":2,"collection":"notes","kind":"note","content":"version two","origin":"User","source":"cli","status":"Active","created_at":2}),
        ]
        .iter()
        .map(|v| format!("{v}\n"))
        .collect::<String>()
    );
    let file = a.path().join("two.jsonl");
    std::fs::write(&file, dump).unwrap();
    assert!(
        run(b.path(), &["import", file.to_str().unwrap()])
            .status
            .success()
    );
    let current = out(&run(b.path(), &["get", &id]));
    assert!(
        current.contains("version: 2") && current.contains("version two"),
        "{current}"
    );
    let first = run(b.path(), &["get", &id, "--version", "1"]);
    assert!(first.status.success(), "{}", err(&first));
    let first = out(&first);
    assert!(
        first.contains("version: 1") && first.contains("version one"),
        "{first}"
    );
    assert!(!first.contains("version two"), "{first}");
    let missing = run(b.path(), &["get", &id, "--version", "9"]);
    assert!(!missing.status.success(), "{}", out(&missing));
}

/// `search --limit N` shows at most N results; without it more come back.
#[test]
fn search_limit_shows_at_most_that_many_results() {
    let home = tempfile::tempdir().unwrap();
    let ids: Vec<String> = (0..3)
        .map(|i| put(home.path(), &format!("limitword number {i}")))
        .collect();
    let shown = |args: &[&str]| {
        let o = run(home.path(), args);
        assert!(o.status.success(), "{}", err(&o));
        let text = out(&o);
        ids.iter().filter(|id| text.contains(&id[..16])).count()
    };
    assert_eq!(shown(&["search", "limitword"]), 3);
    assert_eq!(shown(&["search", "limitword", "--limit", "2"]), 2);
    assert_eq!(shown(&["search", "limitword", "--limit", "1"]), 1);
}

/// `put -` reads the text from standard input, so it stores exactly what `put <text>` stores: the same id.
#[test]
fn put_dash_reads_the_text_from_standard_input() {
    let home = tempfile::tempdir().unwrap();
    let mut child = sageant(home.path())
        .args(["put", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"text that came in on standard input")
        .unwrap();
    let piped = child.wait_with_output().unwrap();
    assert!(piped.status.success(), "{}", err(&piped));
    let id = out(&piped).trim().to_owned();
    assert_eq!(id.len(), 64, "{id:?}");
    let shown = out(&run(home.path(), &["get", &id]));
    assert!(
        shown.contains("text that came in on standard input"),
        "{shown}"
    );
    let again = run(home.path(), &["put", "text that came in on standard input"]);
    assert_eq!(out(&again).trim(), id, "the same text is the same chunk");
}

/// A link kind is spelled exactly; any other spelling is refused and nothing is linked.
#[test]
fn link_refuses_a_kind_it_does_not_know_and_links_nothing() {
    let home = tempfile::tempdir().unwrap();
    let a = put(home.path(), "one");
    let b = put(home.path(), "two");
    let bad = run(home.path(), &["link", &a, "Bogus", &b]);
    assert!(!bad.status.success(), "{}", out(&bad));
    assert!(
        err(&bad).contains("Related"),
        "names the kinds: {}",
        err(&bad)
    );
    assert!(
        !out(&run(home.path(), &["links", &a])).contains("Bogus"),
        "nothing was linked"
    );
}

/// A home that holds `put("version one")` with a second version `version two`, made by importing a hand-written export
/// (the CLI has no way to write a second version).
fn home_with_two_versions() -> (tempfile::TempDir, String) {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let id = put(a.path(), "version one");
    let dump = format!(
        "{{\"sageant_export\":1}}\n{}",
        [
            serde_json::json!({"type":"chunk","id":id,"version":1,"collection":"notes","kind":"note","content":"version one","origin":"User","source":"cli","status":"Active","created_at":1}),
            serde_json::json!({"type":"chunk","id":id,"version":2,"collection":"notes","kind":"note","content":"version two","origin":"User","source":"cli","status":"Active","created_at":2}),
        ]
        .iter()
        .map(|v| format!("{v}\n"))
        .collect::<String>()
    );
    let file = a.path().join("two.jsonl");
    std::fs::write(&file, dump).unwrap();
    assert!(
        run(b.path(), &["import", file.to_str().unwrap()])
            .status
            .success()
    );
    (b, id)
}

/// `share --pin N` shows that version in the other collection whatever the newest becomes; a plain `share` follows the
/// newest version.
#[test]
fn a_pinned_share_shows_its_version_and_a_plain_share_follows_the_newest() {
    let (home, id) = home_with_two_versions();
    put_in(home.path(), "seed", "team");
    let pinned = run(home.path(), &["share", &id, "team", "--pin", "1"]);
    assert!(pinned.status.success(), "{}", err(&pinned));
    let line = |h: &std::path::Path| {
        out(&run(h, &["list", "--collection", "team"]))
            .lines()
            .find(|l| l.contains("[shared from notes]"))
            .unwrap_or_default()
            .to_owned()
    };
    let shown = line(home.path());
    assert!(
        shown.contains("v1") && shown.contains("version one"),
        "{shown}"
    );
    assert!(run(home.path(), &["unshare", &id, "team"]).status.success());
    assert!(run(home.path(), &["share", &id, "team"]).status.success());
    let shown = line(home.path());
    assert!(
        shown.contains("v2") && shown.contains("version two"),
        "{shown}"
    );
}

/// `unshare` removes the listing and nothing else: the chunk is still there in its home collection.
#[test]
fn unshare_leaves_the_chunk_itself_readable_and_listed_at_home() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "stays where it is");
    put_in(home.path(), "seed", "team");
    assert!(run(home.path(), &["share", &id, "team"]).status.success());
    assert!(run(home.path(), &["unshare", &id, "team"]).status.success());
    let got = out(&run(home.path(), &["get", &id]));
    assert!(
        got.contains("stays where it is") && got.contains("collection: notes"),
        "{got}"
    );
    assert!(
        out(&run(home.path(), &["list", "--collection", "notes"])).contains(&id),
        "still listed at home"
    );
    assert!(
        !out(&run(home.path(), &["list", "--collection", "team"])).contains(&id),
        "no longer listed in team"
    );
}

/// `links` shows a link from the chunk and a link made to it, so the target side sees it too.
#[test]
fn links_shows_a_link_made_to_the_chunk_as_well_as_from_it() {
    let home = tempfile::tempdir().unwrap();
    let a = put(home.path(), "source chunk");
    let b = put(home.path(), "target chunk");
    assert!(
        run(home.path(), &["link", &a, "Related", &b])
            .status
            .success()
    );
    let line = format!("{a} --Related--> {b}");
    assert_eq!(out(&run(home.path(), &["links", &a])).trim(), line);
    assert_eq!(
        out(&run(home.path(), &["links", &b])).trim(),
        line,
        "the target sees the link made to it"
    );
}

/// The README says `serve` run by hand with no client exits at once with this message.
#[test]
fn serve_with_no_client_exits_with_the_message_the_readme_quotes() {
    let home = tempfile::tempdir().unwrap();
    let o = run(home.path(), &["serve"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(
        err(&o).contains("cannot start the MCP server: connection closed: initialize request"),
        "{}",
        err(&o)
    );
}

/// `maintain` starts above 75% of a collection's budget and archives down to 65%. Exactly 75% is comfortable and one
/// byte more is pressured; the target is 65% of the budget; the plan leaves the collection at or under it. (Which chunk
/// goes first is not pinned here: these chunks are the same age.)
#[test]
fn maintain_starts_above_75_percent_and_aims_for_65_percent_of_the_budget() {
    let home = tempfile::tempdir().unwrap();
    for c in ['a', 'b', 'c'] {
        put(home.path(), &c.to_string().repeat(250));
    }
    assert!(
        run(home.path(), &["budget", "notes", "1000"])
            .status
            .success()
    );
    let at_the_mark = out(&run(home.path(), &["maintain", "--dry-run"]));
    assert!(
        at_the_mark.contains("750 of 1000 bytes active (comfortable), target 650"),
        "{at_the_mark}"
    );
    assert!(at_the_mark.contains("would archive 0"), "{at_the_mark}");
    put(home.path(), "d"); // 751 bytes: one over the mark
    let over = out(&run(home.path(), &["maintain", "--dry-run"]));
    assert!(
        over.contains("751 of 1000 bytes active (pressured), target 650"),
        "{over}"
    );
    let leaving: u64 = over
        .split("leaving ")
        .nth(1)
        .and_then(|r| r.split(' ').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no 'leaving N bytes' in {over}"));
    assert!(leaving <= 650, "the plan reaches the target: {over}");
    assert!(
        over.contains("would archive 1"),
        "no more than needed: {over}"
    );
}

/// `--home DIR` puts the store in DIR for the commands that need no other argument, even when `SAGEANT_HOME` names
/// another directory: the store appears in DIR and not in the one the environment names. (The README's list of commands is
/// checked against `--help` elsewhere; this is the effect.)
#[test]
fn home_puts_the_store_where_it_says_and_not_where_the_environment_says() {
    for cmd in [
        &["list"][..],
        &["info"],
        &["budget"],
        &["reindex"],
        &["export"],
        &["maintain", "--dry-run"],
    ] {
        let env_home = tempfile::tempdir().unwrap();
        let flag_home = tempfile::tempdir().unwrap();
        let o = sageant(env_home.path())
            .arg("--home")
            .arg(flag_home.path())
            .args(cmd)
            .output()
            .unwrap();
        assert!(o.status.success(), "{cmd:?}: {}", err(&o));
        assert!(
            flag_home.path().join("backend").exists(),
            "{cmd:?}: the store is in the --home directory"
        );
        assert!(
            !env_home.path().join("backend").exists(),
            "{cmd:?}: nothing was written where SAGEANT_HOME points"
        );
    }
}

/// `add` takes `txt` and `md` files by default (whatever the case of the extension), gives them the kind `note` unless
/// `--kind` says otherwise, and takes other extensions only when `--ext` names them.
#[test]
fn add_takes_txt_and_md_by_default_and_gives_them_the_kind_asked_for() {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("a.txt", "plain text body"),
        ("b.md", "markdown body"),
        ("c.TXT", "shouting extension body"),
        ("d.rs", "rust source body"),
    ] {
        std::fs::write(folder.path().join(name), text).unwrap();
    }
    let dir = folder.path().to_str().unwrap();

    let default = tempfile::tempdir().unwrap();
    let o = run(default.path(), &["add", dir]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(err(&o).contains("added 3 "), "{}", err(&o));
    let listed = out(&run(default.path(), &["list"]));
    assert_eq!(listed.lines().count(), 3, "{listed}");
    assert!(
        listed.lines().all(|l| l.contains("notes/note")),
        "the default kind is note: {listed}"
    );
    assert!(
        !listed.contains("rust source body"),
        "control: .rs is left out"
    );

    let kinded = tempfile::tempdir().unwrap();
    assert!(
        run(kinded.path(), &["add", dir, "--kind", "doc"])
            .status
            .success()
    );
    let listed = out(&run(kinded.path(), &["list"]));
    assert!(
        listed.lines().count() == 3 && listed.lines().all(|l| l.contains("notes/doc")),
        "{listed}"
    );

    let only_rs = tempfile::tempdir().unwrap();
    assert!(
        run(only_rs.path(), &["add", dir, "--ext", "rs"])
            .status
            .success()
    );
    let listed = out(&run(only_rs.path(), &["list"]));
    assert!(
        listed.lines().count() == 1 && listed.contains("rust source body"),
        "{listed}"
    );
}

/// Each `search` line is a score, the chunk id and a snippet, in that order; a long text is cut with `...`, a short one
/// is shown whole. (The score's value is the retriever's business, so only its shape is pinned.)
#[test]
fn a_search_line_is_a_score_then_the_chunk_id_then_a_snippet() {
    let home = tempfile::tempdir().unwrap();
    let long = "ownership is the rule the borrow checker enforces across every Rust program you will write";
    let short = "ownership in brief";
    let long_id = put(home.path(), long);
    let short_id = put(home.path(), short);
    put(home.path(), "tomatoes need sun and water");
    let found = out(&run(home.path(), &["search", "ownership"]));
    let lines: Vec<&str> = found.lines().collect();
    assert_eq!(lines.len(), 2, "{found}");
    let by_id = |id: &str| {
        lines
            .iter()
            .find(|l| l.contains(id))
            .unwrap_or_else(|| panic!("no line for {id} in {found}"))
            .to_string()
    };
    for (id, text, cut) in [(&long_id, long, true), (&short_id, short, false)] {
        let line = by_id(id);
        let mut parts = line.trim_start().splitn(3, "  ");
        let score: u32 = parts
            .next()
            .unwrap()
            .parse()
            .unwrap_or_else(|_| panic!("score first: {line}"));
        assert!(score > 0, "{line}");
        assert_eq!(
            parts.next().unwrap(),
            id,
            "the id is the second column: {line}"
        );
        let snippet = parts.next().unwrap();
        if cut {
            assert!(snippet.ends_with("..."), "a long text is cut: {line}");
            assert!(snippet.len() < text.len(), "{line}");
            assert!(
                text.starts_with(snippet.trim_end_matches("...").trim_end()),
                "{line}"
            );
        } else {
            assert_eq!(snippet, text, "a short text is whole: {line}");
        }
    }
}

#[test]
fn forget_help_says_putting_the_same_text_again_stores_it_again() {
    let home = tempfile::tempdir().unwrap();
    let help = out(&run(home.path(), &["forget", "--help"]));
    assert!(
        help.contains("unretrievable")
            && help.contains("putting the same text again stores it again"),
        "{help}"
    );
    assert!(!help.contains("cannot be fetched again"), "{help}");

    let id = put(home.path(), "a note to forget and write again");
    assert!(run(home.path(), &["forget", &id]).status.success());
    assert!(
        !run(home.path(), &["get", &id]).status.success(),
        "forgotten: get fails"
    );
    let again = run(home.path(), &["put", "a note to forget and write again"]);
    assert!(again.status.success(), "{}", err(&again));
    assert_eq!(out(&again).trim(), id, "the same text has the same id");
    assert!(
        err(&again).contains("stored in notes (version 1)"),
        "{}",
        err(&again)
    );
    let got = run(home.path(), &["get", &id]);
    assert!(
        got.status.success() && out(&got).contains("a note to forget and write again"),
        "{}",
        out(&got)
    );
}

/// `maintain` archives the chunk of lowest worth first, not the oldest: two older chunks that link to each other are
/// worth more than a newer chunk with no links, so the newer one goes.
#[test]
fn maintain_archives_the_chunk_of_lowest_worth_first_not_the_oldest() {
    let home = tempfile::tempdir().unwrap();
    let a = put(home.path(), "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"); // 30 bytes, oldest
    std::thread::sleep(std::time::Duration::from_millis(20));
    let b = put(home.path(), "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"); // 30 bytes
    std::thread::sleep(std::time::Duration::from_millis(20));
    let lone = put(home.path(), "cccccccccccccccccccccccccccccc"); // 30 bytes, newest, no links
    assert!(
        run(home.path(), &["link", &a, "Related", &b])
            .status
            .success()
    );
    assert!(
        run(home.path(), &["budget", "notes", "100"])
            .status
            .success()
    );
    // 90 of 100 is over the mark; one archive brings it to 60, under the 65 target.
    let done = run(home.path(), &["maintain"]);
    assert!(done.status.success(), "{}", err(&done));
    assert!(out(&done).contains("archived 1"), "{}", out(&done));
    let status = |id: &str| out(&run(home.path(), &["get", id]));
    assert!(
        status(&lone).contains("status: Archived"),
        "{}",
        status(&lone)
    );
    assert!(!status(&a).contains("status: Archived"), "{}", status(&a));
    assert!(!status(&b).contains("status: Archived"), "{}", status(&b));
}

// ---- README claims: the forget and unarchive usage, and what a re-put after a forget is ----

#[test]
fn the_readme_shows_forget_and_unarchive_with_an_id_and_says_what_a_re_put_is() {
    let readme =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md")).unwrap();
    for usage in [
        "`unarchive <id>`",
        "`forget <id> [--reason <why>]`",
        "none of the old history, links or trust",
        "an id you have already given out still answers \"forgotten\"",
        "`sageant share` only lists a chunk in another collection of the same store",
    ] {
        assert!(readme.contains(usage), "README lacks {usage:?}");
    }
    let home = tempfile::tempdir().unwrap();
    for cmd in ["forget", "unarchive"] {
        let help = out(&run(home.path(), &[cmd, "--help"]));
        assert!(help.contains("<ID>"), "{cmd} takes an id: {help}");
    }
    assert!(out(&run(home.path(), &["forget", "--help"])).contains("--reason"));
    // What the README says a re-put is: a new chunk, same id, version 1, no old history, no links.
    let a = put(home.path(), "alpha note");
    let b = put(home.path(), "beta note");
    assert!(
        run(home.path(), &["link", &a, "Related", &b])
            .status
            .success()
    );
    assert!(run(home.path(), &["forget", &a]).status.success());
    let got = run(home.path(), &["get", &a]);
    assert!(
        format!("{}{}", out(&got), err(&got)).contains("forgotten"),
        "a forgotten id still answers forgotten"
    );
    assert_eq!(put(home.path(), "alpha note"), a, "the same id");
    let history = out(&run(home.path(), &["history", &a]));
    assert_eq!(history.lines().count(), 1, "one version only: {history}");
    assert!(history.starts_with("v1 "), "{history}");
    assert!(out(&run(home.path(), &["links", &a])).trim().is_empty());
    assert!(out(&run(home.path(), &["links", &b])).trim().is_empty());
}

// ---- README claims: what forget and unarchive print, and what a re-put shows ----

#[test]
fn the_readme_says_what_forget_unarchive_and_a_re_put_do_and_the_runs_agree() {
    let readme =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md")).unwrap();
    for said in [
        "`link`, `archive` and `unarchive` print nothing when they work",
        "forgotten: <id> is erased from the store files (its bytes were zeroed as they were freed). Copies your file system, snapshots or backups keep are not touched.",
        "forgotten: <id> is now unretrievable, not erased: its stored copy was overwritten where the database allows it, but this database can leave stale fragments of it in the file.",
        "that chunk was forgotten",
        "the tombstone no longer answers for that id",
        "marker to 2, as the first remote link does",
        "A chunk is one stored note; a collection is a named group of chunks",
    ] {
        assert!(readme.contains(said), "README lacks {said:?}");
    }
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "gamma note");
    assert!(run(home.path(), &["archive", &id]).stdout.is_empty());
    let un = run(home.path(), &["unarchive", &id]);
    assert!(un.status.success() && un.stdout.is_empty() && un.stderr.is_empty());
    let f = run(home.path(), &["forget", &id]);
    assert!(
        out(&f).starts_with(&format!("forgotten: {id} is ")),
        "{}",
        out(&f)
    );
    assert_eq!(out(&f).lines().count(), 1, "one line");
    // The README quotes the line with `<id>` for the id; the run must print exactly that sentence.
    assert_eq!(
        out(&f).trim_end(),
        "forgotten: <id> is erased from the store files (its bytes were zeroed as they were freed). Copies your file system, snapshots or backups keep are not touched.".replace("<id>", &id)
    );
    let gone = run(home.path(), &["get", &id]);
    assert!(!gone.status.success() && err(&gone).contains("that chunk was forgotten"));
    assert_eq!(put(home.path(), "gamma note"), id);
    let back = run(home.path(), &["get", &id]);
    assert!(back.status.success() && out(&back).contains("gamma note"));
}

// ---- README claim: pins and budgets are not in `export` ----

#[test]
fn an_export_carries_no_pin_and_no_budget_and_an_import_sets_none() {
    let home = tempfile::tempdir().unwrap();
    let id = put(home.path(), "a pinned chunk under a budget");
    assert!(
        run(home.path(), &["budget", "notes", "1000000"])
            .status
            .success()
    );
    assert!(run(home.path(), &["pin", &id]).status.success());
    // Control: both are set here, so the settings exist to be left out.
    assert!(out(&run(home.path(), &["budget"])).contains("notes"));
    let dump = export(home.path());
    for line in dump.lines().skip(1) {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let kind = v["type"].as_str().unwrap();
        assert!(
            ["chunk", "link", "share", "remote_link"].contains(&kind),
            "an export line of type {kind}: {line}"
        );
    }
    let file = home.path().join("dump.jsonl");
    std::fs::write(&file, &dump).unwrap();
    let fresh = tempfile::tempdir().unwrap();
    assert!(
        run(fresh.path(), &["import", file.to_str().unwrap()])
            .status
            .success()
    );
    assert!(
        !out(&run(fresh.path(), &["budget"])).contains("notes"),
        "an import sets no budget"
    );
}

// ---- README claims: what put prints, where an id comes from ----

#[test]
fn the_readme_says_what_put_prints_and_that_an_id_comes_from_text_and_collection() {
    let readme =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md")).unwrap();
    for said in [
        "prints the new chunk's full 64-character id, and says `stored in notes (version 1)`",
        "a chunk's id comes from its text and its collection",
        "No sageant command shows or lowers the marker",
    ] {
        assert!(readme.contains(said), "README lacks {said:?}");
    }
    let home = tempfile::tempdir().unwrap();
    let first = run(home.path(), &["put", "same text"]);
    let id = out(&first).trim().to_owned();
    assert_eq!(id.len(), 64, "the full id on stdout: {id:?}");
    assert!(
        err(&first).contains("stored in notes (version 1)"),
        "{}",
        err(&first)
    );
    assert_eq!(
        put(home.path(), "same text"),
        id,
        "the same text and collection, the same id"
    );
    let other = run(home.path(), &["put", "same text", "--collection", "other"]);
    assert_ne!(out(&other).trim(), id, "another collection, another id");
}
