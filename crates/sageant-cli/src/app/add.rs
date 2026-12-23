// SPDX-License-Identifier: MIT OR Apache-2.0
//! `sageant add FOLDER`: put the text files of a folder into the store.
//!
//! **It never reads outside the folder.** The walk is over real directory entries only: a symbolic link (to a file or
//! a directory) is skipped and counted, never followed, so a link inside the folder cannot lead anywhere else, and
//! nothing can loop. A Windows directory junction (not reported as a link by the platform's file type) is caught by the
//! second check: before a file is read, its fully resolved path must still lie inside the folder's resolved path. A
//! name like `..` cannot occur in a directory listing; the folder argument itself is whatever the person typed.

use std::path::{Path, PathBuf};

use sageant::{Error, NewChunk, Origin, Writer};
use sageant_lexical::TextIndex;

use super::{App, Failure, fail, now};

/// What `add` did.
#[derive(Debug, Default)]
pub struct Summary {
    pub added: usize,
    pub present: usize,
    pub links: usize,
    pub outside: usize,
    pub too_large: usize,
    pub unreadable: usize,
    pub other: usize,
}

/// Where to look and what to take.
pub struct Options {
    pub collection: String,
    pub kind: String,
    pub extensions: Vec<String>,
    pub max_bytes: u64,
}

/// Whether `path`, fully resolved (links, `..`, junctions), still lies inside `root` (itself resolved).
fn resolves_inside(path: &Path, root: &Path) -> bool {
    std::fs::canonicalize(path).is_ok_and(|real| real.starts_with(root))
}

/// What a directory entry is, as `walk` sees it (without following a link).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Link,
    Dir,
    File,
    Other,
}

/// The questions `walk` and `add` put to the file system. A test swaps one answer to reach a branch that a real
/// folder cannot be made to reach on every host (an entry that vanishes mid-walk, a junction, a read that fails).
#[derive(Clone, Copy)]
struct Fs {
    kind: fn(&Path) -> std::io::Result<Kind>,
    resolves_inside: fn(&Path, &Path) -> bool,
    read: fn(&Path) -> std::io::Result<Vec<u8>>,
}

fn real_kind(path: &Path) -> std::io::Result<Kind> {
    // `symlink_metadata` does not follow: a link is seen as a link.
    let kind = std::fs::symlink_metadata(path)?.file_type();
    Ok(if kind.is_symlink() {
        Kind::Link
    } else if kind.is_dir() {
        Kind::Dir
    } else if kind.is_file() {
        Kind::File
    } else {
        Kind::Other
    })
}

const REAL: Fs = Fs {
    kind: real_kind,
    resolves_inside,
    read: |path| std::fs::read(path),
};

fn wanted(path: &Path, extensions: &[String]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// The files under `root` that may be read, in a stable order, counting what was refused.
fn walk(
    root: &Path,
    canonical_root: &Path,
    summary: &mut Summary,
    fs: &Fs,
) -> Result<Vec<PathBuf>, Failure> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries = std::fs::read_dir(&dir)
            .map_err(|e| fail(format!("cannot read {}: {e}", dir.display())))?;
        let mut names: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        names.sort();
        for path in names {
            let Ok(kind) = (fs.kind)(&path) else {
                summary.unreadable += 1;
                continue;
            };
            match kind {
                Kind::Link => summary.links += 1,
                // A junction looks like a directory; its resolved path gives it away.
                Kind::Dir if (fs.resolves_inside)(&path, canonical_root) => pending.push(path),
                Kind::Dir => summary.outside += 1,
                Kind::File => files.push(path),
                Kind::Other => summary.other += 1,
            }
        }
    }
    files.sort();
    Ok(files)
}

pub fn add(app: &mut App, folder: &Path, options: &Options) -> Result<Summary, Failure> {
    add_with(app, folder, options, &REAL)
}

fn add_with(app: &mut App, folder: &Path, options: &Options, fs: &Fs) -> Result<Summary, Failure> {
    if !folder.is_dir() {
        return Err(fail(format!("{} is not a folder", folder.display())));
    }
    let canonical_root = std::fs::canonicalize(folder)
        .map_err(|e| fail(format!("cannot resolve {}: {e}", folder.display())))?;
    let mut summary = Summary::default();
    let files = walk(folder, &canonical_root, &mut summary, fs)?;
    let actor = app.actor.clone();
    for path in files {
        if !wanted(&path, &options.extensions) {
            summary.other += 1;
            continue;
        }
        // Re-check at the moment of reading: the file must still resolve to somewhere inside the folder.
        if !(fs.resolves_inside)(&path, &canonical_root) {
            summary.outside += 1;
            continue;
        }
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        if size > options.max_bytes {
            summary.too_large += 1;
            continue;
        }
        let Ok(bytes) = (fs.read)(&path) else {
            summary.unreadable += 1;
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            summary.unreadable += 1;
            continue;
        };
        if text.trim().is_empty() {
            summary.other += 1;
            continue;
        }
        let relative = path
            .strip_prefix(folder)
            .unwrap_or(&path)
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let new = NewChunk::new(
            &options.collection,
            &options.kind,
            &text,
            Origin::User,
            &relative,
        );
        match Writer::put(&mut app.store, new, &actor, now()) {
            Ok(r) => {
                app.retriever.index_mut().index(&r, &text)?;
                summary.added += 1;
            }
            Err(Error::Conflict { .. }) => summary.present += 1,
            Err(Error::NotNormalised { .. } | Error::TooLarge { .. } | Error::Invalid(_)) => {
                summary.unreadable += 1
            }
            Err(e) => return Err(Failure::from(e)),
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_inside_only_if_it_resolves_inside() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("root");
        let outside = base.path().join("outside");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join("sub/in.txt"), "in").unwrap();
        std::fs::write(outside.join("out.txt"), "out").unwrap();
        let canonical_root = std::fs::canonicalize(&root).unwrap();
        assert!(resolves_inside(&root.join("sub/in.txt"), &canonical_root));
        // Lexically under the folder, but `..` leads out: the resolved path is outside.
        let sneaky = root
            .join("sub")
            .join("..")
            .join("..")
            .join("outside")
            .join("out.txt");
        assert!(
            sneaky.starts_with(&root),
            "the test path really looks inside"
        );
        assert!(!resolves_inside(&sneaky, &canonical_root));
        assert!(!resolves_inside(&outside.join("out.txt"), &canonical_root));
        assert!(
            !resolves_inside(&root.join("missing.txt"), &canonical_root),
            "a path that cannot be resolved is not inside"
        );
    }

    fn named(path: &Path, name: &str) -> bool {
        path.file_name().and_then(|n| n.to_str()) == Some(name)
    }

    fn folder_with(names: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for n in names {
            std::fs::write(dir.path().join(n), format!("text of {n}")).unwrap();
        }
        dir
    }

    fn options() -> Options {
        Options {
            collection: "notes".into(),
            kind: "note".into(),
            extensions: vec!["txt".into()],
            max_bytes: 1 << 20,
        }
    }

    #[test]
    fn an_entry_whose_kind_cannot_be_read_is_counted_unreadable() {
        let dir = folder_with(&["a.txt", "gone.txt"]);
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let fs = Fs {
            kind: |p| {
                if named(p, "gone.txt") {
                    Err(std::io::ErrorKind::NotFound.into())
                } else {
                    real_kind(p)
                }
            },
            ..REAL
        };
        let mut s = Summary::default();
        let files = walk(dir.path(), &root, &mut s, &fs).unwrap();
        assert_eq!((s.unreadable, files.len()), (1, 1), "{s:?}");
        assert!(named(&files[0], "a.txt"));
    }

    #[test]
    fn a_directory_that_resolves_outside_is_counted_and_not_entered() {
        let dir = folder_with(&["a.txt"]);
        std::fs::create_dir(dir.path().join("jct")).unwrap();
        std::fs::write(dir.path().join("jct/inner.txt"), "inner").unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let fs = Fs {
            resolves_inside: |p, r| !named(p, "jct") && resolves_inside(p, r),
            ..REAL
        };
        let mut s = Summary::default();
        let files = walk(dir.path(), &root, &mut s, &fs).unwrap();
        assert_eq!((s.outside, files.len()), (1, 1), "{s:?}");
        assert!(
            named(&files[0], "a.txt"),
            "nothing inside the directory is listed"
        );
    }

    #[test]
    fn an_entry_of_another_kind_is_counted() {
        let dir = folder_with(&["a.txt", "pipe"]);
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let fs = Fs {
            kind: |p| {
                if named(p, "pipe") {
                    Ok(Kind::Other)
                } else {
                    real_kind(p)
                }
            },
            ..REAL
        };
        let mut s = Summary::default();
        let files = walk(dir.path(), &root, &mut s, &fs).unwrap();
        assert_eq!((s.other, files.len()), (1, 1), "{s:?}");
    }

    #[test]
    fn a_file_that_moved_outside_before_it_was_read_is_counted_and_left() {
        let dir = folder_with(&["a.txt", "moved.txt"]);
        let store = tempfile::tempdir().unwrap();
        let mut app = App::open(store.path()).unwrap();
        let fs = Fs {
            resolves_inside: |p, r| !named(p, "moved.txt") && resolves_inside(p, r),
            ..REAL
        };
        let s = add_with(&mut app, dir.path(), &options(), &fs).unwrap();
        assert_eq!((s.added, s.outside), (1, 1), "{s:?}");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_counted_unreadable() {
        let dir = folder_with(&["a.txt", "locked.txt"]);
        let store = tempfile::tempdir().unwrap();
        let mut app = App::open(store.path()).unwrap();
        let fs = Fs {
            read: |p| {
                if named(p, "locked.txt") {
                    Err(std::io::ErrorKind::PermissionDenied.into())
                } else {
                    std::fs::read(p)
                }
            },
            ..REAL
        };
        let s = add_with(&mut app, dir.path(), &options(), &fs).unwrap();
        assert_eq!((s.added, s.unreadable), (1, 1), "{s:?}");
    }

    #[test]
    fn extensions_match_regardless_of_case() {
        let exts = vec!["txt".to_owned(), "md".to_owned()];
        assert!(wanted(Path::new("a/B.TXT"), &exts));
        assert!(wanted(Path::new("notes.md"), &exts));
        assert!(!wanted(Path::new("notes.rs"), &exts));
        assert!(!wanted(Path::new("noextension"), &exts));
    }
}
