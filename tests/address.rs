// SPDX-License-Identifier: MIT OR Apache-2.0
//! X4 address (design note DESIGN-CROSS-GRAPH-LINKS.md s1): graph id + chunk id + optional pin, with a scheme-versioned
//! text form. Written before the code.

use sageant::{Address, Error, GraphId, Pin, PinCheck, sha256_hex};

const G: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const C: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn h(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

#[test]
fn a_graph_id_is_64_lowercase_hex_and_nothing_else() {
    assert_eq!(GraphId::parse(G).unwrap().as_str(), G);
    for bad in [
        "",
        &G[..63],
        &format!("{G}0"),
        &G.to_uppercase(),
        &format!("g{}", &G[1..]),
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde ",
    ] {
        assert_eq!(
            GraphId::parse(bad),
            Err(Error::Invalid("graph id")),
            "{bad:?}"
        );
    }
}

#[test]
fn a_graph_id_from_a_seed_is_the_hash_of_it_and_differs_per_seed() {
    let a = GraphId::from_seed(b"one");
    assert_eq!(a.as_str(), h("one"));
    assert_ne!(a, GraphId::from_seed(b"two"));
    assert_eq!(a, GraphId::parse(a.as_str()).unwrap());
}

#[test]
fn a_floating_address_round_trips() {
    let a = Address::new(
        GraphId::parse(G).unwrap(),
        sageant::ChunkId::parse(C).unwrap(),
        None,
    );
    let text = a.to_string();
    assert_eq!(text, format!("sageant:1:{G}/{C}"));
    assert_eq!(Address::parse(&text).unwrap(), a);
    assert!(!a.is_pinned());
}

#[test]
fn a_pinned_address_round_trips_with_version_algorithm_and_hash() {
    let pin = Pin::sha256(3, &h("text")).unwrap();
    let a = Address::new(
        GraphId::parse(G).unwrap(),
        sageant::ChunkId::parse(C).unwrap(),
        Some(pin),
    );
    let text = a.to_string();
    assert_eq!(text, format!("sageant:1:{G}/{C}@3:sha-256:{}", h("text")));
    let back = Address::parse(&text).unwrap();
    assert_eq!(back, a);
    assert!(back.is_pinned());
    assert_eq!(back.pin().unwrap().version(), 3);
    assert_eq!(back.pin().unwrap().algorithm(), "sha-256");
    assert_eq!(back.pin().unwrap().content_hash(), h("text"));
}

#[test]
fn only_scheme_version_one_is_read() {
    for bad in [
        format!("sageant:2:{G}/{C}"),
        format!("sageant:{G}/{C}"),
        format!("sageant:01:{G}/{C}"),
        format!("SAGEANT:1:{G}/{C}"),
        format!("other:1:{G}/{C}"),
        format!("1:{G}/{C}"),
        String::new(),
    ] {
        assert_eq!(
            Address::parse(&bad),
            Err(Error::Invalid("address scheme")),
            "{bad:?}"
        );
    }
}

#[test]
fn a_malformed_body_is_refused_by_name() {
    let cases: Vec<(String, &str)> = vec![
        (format!("sageant:1:{G}"), "address"),
        (format!("sageant:1:{G}/"), "id"),
        (format!("sageant:1:{G}/{C}/x"), "address"),
        (format!("sageant:1:{}/{C}", &G[1..]), "graph id"),
        (format!("sageant:1:{G}/{}", &C[1..]), "id"),
        (format!("sageant:1:{}/{C}", G.to_uppercase()), "graph id"),
        (format!("sageant:1:{G}/{C}@"), "pin"),
        (format!("sageant:1:{G}/{C}@3"), "pin"),
        (format!("sageant:1:{G}/{C}@3:sha-256"), "pin"),
        (
            format!("sageant:1:{G}/{C}@0:sha-256:{}", h("x")),
            "pin version",
        ),
        (
            format!("sageant:1:{G}/{C}@03:sha-256:{}", h("x")),
            "pin version",
        ),
        (
            format!("sageant:1:{G}/{C}@+3:sha-256:{}", h("x")),
            "pin version",
        ),
        (
            format!("sageant:1:{G}/{C}@x:sha-256:{}", h("x")),
            "pin version",
        ),
        (
            format!("sageant:1:{G}/{C}@4294967296:sha-256:{}", h("x")),
            "pin version",
        ),
        (
            format!("sageant:1:{G}/{C}@3:sha-256:{}", h("x").to_uppercase()),
            "hash",
        ),
        (
            format!("sageant:1:{G}/{C}@3:sha-256:{}", &h("x")[..62]),
            "hash",
        ),
        (format!("sageant:1:{G}/{C}@3:sha-256:"), "hash"),
        (format!("sageant:1:{G}/{C}@3::{}", h("x")), "hash algorithm"),
        (
            format!("sageant:1:{G}/{C}@3:SHA-256:{}", h("x")),
            "hash algorithm",
        ),
        (format!("sageant:1:{G}/{C}@3:sha-256:{}:x", h("x")), "hash"),
    ];
    for (text, field) in cases {
        assert_eq!(
            Address::parse(&text),
            Err(Error::Invalid(field)),
            "{text:?}"
        );
    }
}

#[test]
fn a_truncated_sha_256_is_refused_in_every_spelling() {
    for alg in [
        "sha-256-128",
        "sha-256-32",
        "sha-256-96",
        "sha-256-120",
        "sha-256-64",
    ] {
        assert_eq!(
            Address::parse(&format!("sageant:1:{G}/{C}@1:{alg}:{}", &h("x")[..16])),
            Err(Error::Invalid("hash")),
            "{alg}"
        );
    }
    assert_eq!(Pin::sha256(1, &h("x")[..32]), Err(Error::Invalid("hash")));
}

#[test]
fn another_algorithm_is_kept_as_written_and_never_matches() {
    let long = "ab".repeat(32);
    let text = format!("sageant:1:{G}/{C}@2:blake3:{long}");
    let a = Address::parse(&text).unwrap();
    assert_eq!(a.to_string(), text);
    let pin = a.pin().unwrap();
    assert_eq!(pin.algorithm(), "blake3");
    assert_eq!(
        pin.check(&long),
        PinCheck::Unverifiable,
        "never equal by accident"
    );
    assert_eq!(pin.check(&h("x")), PinCheck::Unverifiable);
}

#[test]
fn a_sha_256_pin_matches_only_the_same_content_hash() {
    let pin = Pin::sha256(1, &h("text")).unwrap();
    assert_eq!(pin.check(&h("text")), PinCheck::Match);
    assert_eq!(pin.check(&h("other")), PinCheck::Mismatch);
    assert_eq!(pin.check(&h("text").to_uppercase()), PinCheck::Mismatch);
    assert_eq!(pin.check(""), PinCheck::Mismatch);
}

#[test]
fn an_address_in_the_own_graph_is_recognised_as_local() {
    let own = GraphId::parse(G).unwrap();
    let a = Address::new(own.clone(), sageant::ChunkId::parse(C).unwrap(), None);
    assert!(a.is_local(&own));
    assert!(!a.is_local(&GraphId::from_seed(b"someone else")));
}

#[test]
fn two_graphs_holding_the_same_text_give_the_same_chunk_id_and_different_addresses() {
    // The reason an address needs the graph (survey s2): the chunk id is derived from collection and content only.
    let (a, b) = (GraphId::from_seed(b"a"), GraphId::from_seed(b"b"));
    let id = sageant::ChunkId::parse(C).unwrap();
    let (x, y) = (Address::new(a, id.clone(), None), Address::new(b, id, None));
    assert_ne!(x, y);
    assert_ne!(x.to_string(), y.to_string());
}

#[test]
fn the_text_form_is_url_safe_ascii() {
    let a = Address::new(
        GraphId::parse(G).unwrap(),
        sageant::ChunkId::parse(C).unwrap(),
        Some(Pin::sha256(7, &h("t")).unwrap()),
    );
    assert!(
        a.to_string()
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b":/@-".contains(&b)),
        "no uppercase, '+', '=' or other characters that need escaping"
    );
}
