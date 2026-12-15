// SPDX-License-Identifier: MIT OR Apache-2.0
use core::fmt;

/// Why an operation was refused. A refused write changes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Text is not known to be NFC-normalised; `at` is the byte offset of the first byte that could not be verified.
    NotNormalised {
        /// Byte offset of the first non-ASCII byte.
        at: usize,
    },
    /// Content is over the collection's byte cap.
    TooLarge {
        /// Size of the refused content in bytes.
        measured: usize,
        /// The collection's cap in bytes.
        cap: usize,
    },
    /// The pinned bytes of a collection would be over half of its budget.
    PinCap {
        /// The pinned bytes there would be.
        pinned: u64,
        /// Half of the budget, rounded down.
        cap: u64,
    },
    /// The id or version does not exist.
    NotFound,
    /// The write would not change anything, or the expected version is not the current one.
    Conflict {
        /// The version the caller's write was based on (0 for a first write).
        expected: u32,
        /// The version found in the store.
        found: u32,
    },
    /// The text matched a secret screen. Carries the match class only, never the text or its position.
    SecretRefused {
        /// Class of the match, such as `registered-secret`.
        class: &'static str,
    },
    /// The link would point a chunk at itself, or close a cycle in `part-of` or `derived-from`.
    LinkCycle,
    /// This exact link (source, kind, target) already exists.
    DuplicateLink,
    /// The chunk was forgotten; only its tombstone remains.
    Forgotten,
    /// The operation does not apply to the chunk's current state.
    BadState(&'static str),
    /// A required field is empty; names the field.
    Invalid(&'static str),
    /// A stored record failed verification; says which part.
    Corrupt(&'static str),
    /// A storage backend failed; the backend's own message (never chunk content).
    Backend(String),
    /// The store was written by a newer format than this build knows, so this build will not write to it (it can
    /// still read). Carries two numbers only.
    StoreFormat {
        /// The format number recorded in the store.
        found: u32,
        /// The newest format this build writes.
        supported: u32,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotNormalised { at } => {
                write!(f, "text not verifiably NFC (first non-ASCII byte at {at})")
            }
            Self::TooLarge { measured, cap } => {
                write!(f, "content is {measured} bytes, cap is {cap}")
            }
            Self::PinCap { pinned, cap } => {
                write!(
                    f,
                    "pins would hold {pinned} bytes, the cap is {cap} (half the budget)"
                )
            }
            Self::NotFound => f.write_str("not found"),
            Self::Conflict { expected, found } => {
                write!(f, "conflict: expected version {expected}, found {found}")
            }
            Self::SecretRefused { class } => {
                write!(f, "refused: text matched a secret screen ({class})")
            }
            Self::LinkCycle => f.write_str("link would form a cycle"),
            Self::DuplicateLink => f.write_str("link already exists"),
            Self::Forgotten => f.write_str("forgotten"),
            Self::BadState(why) => write!(f, "bad state: {why}"),
            Self::Invalid(field) => write!(f, "empty {field}"),
            Self::Corrupt(why) => write!(f, "corrupt record: {why}"),
            Self::Backend(msg) => write!(f, "storage backend: {msg}"),
            Self::StoreFormat { found, supported } => write!(
                f,
                "store format {found} is newer than this build supports ({supported}); upgrade sageant to write to it"
            ),
        }
    }
}

impl core::error::Error for Error {}
