// SPDX-License-Identifier: MIT OR Apache-2.0
//! X4 remote links (design note s2, s3): the record a store keeps for a link to a chunk in another graph, and the stub
//! of the target's description it may carry. Written before the code.

use sageant::{
    Address, ChunkId, Error, GraphId, LinkKind, MAX_REMOTE_LINKS, Pin, RemoteLink, Stub, Timestamp,
};

fn target() -> Address {
    Address::new(
        GraphId::from_seed(b"them"),
        ChunkId::parse(&"ab".repeat(32)).unwrap(),
        Some(Pin::sha256(2, &"cd".repeat(32)).unwrap()),
    )
}

fn from() -> ChunkId {
    ChunkId::parse(&"01".repeat(32)).unwrap()
}

#[test]
fn only_four_kinds_may_point_into_another_graph() {
    for (kind, ok) in [
        (LinkKind::Cites, true),
        (LinkKind::Related, true),
        (LinkKind::CorroboratedBy, true),
        (LinkKind::ContradictedBy, true),
        (LinkKind::PartOf, false),
        (LinkKind::DerivedFrom, false),
    ] {
        assert_eq!(kind.allows_remote(), ok, "{kind:?}");
    }
}

#[test]
fn a_stub_needs_a_label_and_keeps_label_and_snippet_within_their_caps() {
    let s = Stub::new("A title", "A snippet").unwrap();
    assert_eq!((s.label(), s.snippet()), ("A title", "A snippet"));
    assert!(
        Stub::new("A title", "").is_ok(),
        "an empty snippet is allowed"
    );
    assert_eq!(Stub::new("", "x"), Err(Error::Invalid("stub label")));
    assert!(Stub::new(&"l".repeat(120), "x").is_ok());
    assert_eq!(
        Stub::new(&"l".repeat(121), "x"),
        Err(Error::TooLarge {
            measured: 121,
            cap: 120
        })
    );
    assert!(Stub::new("t", &"s".repeat(400)).is_ok());
    assert_eq!(
        Stub::new("t", &"s".repeat(401)),
        Err(Error::TooLarge {
            measured: 401,
            cap: 400
        })
    );
    // The cap is in bytes, not characters.
    assert_eq!(
        Stub::new(&"é".repeat(61), "x"),
        Err(Error::TooLarge {
            measured: 122,
            cap: 120
        })
    );
}

#[test]
fn a_stub_must_be_nfc() {
    assert!(matches!(
        Stub::new("e\u{301}", "x"),
        Err(Error::NotNormalised { .. })
    ));
    assert!(matches!(
        Stub::new("t", "e\u{301}"),
        Err(Error::NotNormalised { .. })
    ));
}

#[test]
fn a_remote_link_round_trips_with_and_without_a_stub() {
    for stub in [
        None,
        Some(Stub::new("Title", "Snippet\nwith a line break").unwrap()),
        Some(Stub::new("Title only", "").unwrap()),
    ] {
        let link = RemoteLink::new(
            from(),
            3,
            LinkKind::Cites,
            target(),
            stub.clone(),
            Timestamp(42),
        );
        let back = RemoteLink::decode(&link.encode()).unwrap();
        assert_eq!(back, link);
        assert_eq!(back.from(), &from());
        assert_eq!(back.from_version(), 3);
        assert_eq!(back.kind(), LinkKind::Cites);
        assert_eq!(back.target(), &target());
        assert_eq!(back.stub(), stub.as_ref());
        assert_eq!(back.created_at(), Timestamp(42));
    }
}

#[test]
fn a_damaged_remote_link_is_corrupt() {
    let link = RemoteLink::new(from(), 1, LinkKind::Related, target(), None, Timestamp(1));
    let good = link.encode();
    assert_eq!(RemoteLink::decode(b""), Err(Error::Corrupt("header")));
    let mut cut = good.clone();
    cut.truncate(good.len() - 3);
    assert!(RemoteLink::decode(&cut).is_err());
    let text = String::from_utf8(good.clone()).unwrap();
    for (old, new) in [
        ("kind 7\nRelated", "kind 6\nPartOf"),
        ("sageant-remote-link/1", "sageant-remote-link/2"),
    ] {
        let bad = text.replacen(old, new, 1);
        assert_ne!(bad, text, "the damage applied: {old}");
        assert!(RemoteLink::decode(bad.as_bytes()).is_err(), "{old}");
    }
    let mut extra = good;
    extra.extend_from_slice(b"x");
    assert!(RemoteLink::decode(&extra).is_err());
}

#[test]
fn a_remote_link_is_refused_for_a_kind_that_may_not_cross() {
    assert_eq!(
        RemoteLink::check_kind(LinkKind::PartOf),
        Err(Error::Invalid("remote link kind"))
    );
    assert_eq!(RemoteLink::check_kind(LinkKind::Cites), Ok(()));
}

#[test]
fn the_limit_per_chunk_is_sixty_four() {
    assert_eq!(MAX_REMOTE_LINKS, 64);
}
