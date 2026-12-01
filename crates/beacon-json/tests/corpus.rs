//! Corpus and property tests for the JSON layer.

use beacon_core::rng::Rng;
use beacon_json::{parse, parse_str, to_string, to_string_pretty, Value};

fn valid_document() -> String {
    r#"{
        "name": "mutation corpus",
        "seed": 991,
        "nodes": [
            {"id": 1, "x": 10.5, "y": 20, "labels": ["a", "b"]},
            {"id": 2, "x": 30, "y": 40, "labels": []}
        ],
        "enabled": true,
        "missing": null,
        "text": "unicode: \u00e9 \u2603"
    }"#
    .to_string()
}

#[test]
fn document_roundtrips_after_mutation() {
    let base = valid_document().into_bytes();
    let mut rng = Rng::new(0x51C0_FFEE);
    let bytes_alphabet = b"{}[]\",:0123456789.eE+-truefalsenull \\uabcd\n\t";
    let mut parsed = 0u32;
    let mut rejected = 0u32;
    for _ in 0..1000 {
        let mut bytes = base.clone();
        let edits = 1 + rng.below(4);
        for _ in 0..edits {
            if bytes.is_empty() {
                break;
            }
            let index = rng.below(bytes.len() as u64) as usize;
            match rng.below(4) {
                0 => {
                    bytes[index] = bytes_alphabet
                        [rng.below(bytes_alphabet.len() as u64) as usize];
                }
                1 => {
                    bytes.remove(index);
                }
                2 => {
                    let ch = bytes_alphabet[rng.below(bytes_alphabet.len() as u64) as usize];
                    bytes.insert(index, ch);
                }
                _ => {
                    let cut = index.max(1);
                    bytes.truncate(cut);
                }
            }
        }
        match parse(&bytes) {
            Ok(value) => {
                parsed += 1;
                let text = to_string(&value);
                let reparsed = parse_str(&text).expect("serialized json must parse");
                assert_eq!(reparsed, value);
            }
            Err(error) => {
                rejected += 1;
                assert!(!error.message().is_empty());
            }
        }
    }
    assert!(parsed > 0, "corpus should retain some valid documents");
    assert!(rejected > 0, "corpus should produce rejected documents");
}

#[test]
fn random_utf8_fragments_never_panic() {
    let mut rng = Rng::new(0xABCD_1234);
    for _ in 0..1000 {
        let len = rng.below(80) as usize;
        let mut text = String::from("\"");
        for _ in 0..len {
            let ch = char::from_u32(rng.below(0x2FFF) as u32).unwrap_or('x');
            if ch == '"' || ch == '\\' || ch.is_control() {
                text.push('x');
            } else {
                text.push(ch);
            }
        }
        text.push('"');
        let value = parse_str(&text).expect("valid utf-8 string should parse");
        assert!(value.as_str().is_some());
    }
}

#[test]
fn value_count_limit_is_enforced() {
    let mut text = String::from("[");
    for i in 0..200_001usize {
        if i > 0 {
            text.push(',');
        }
        text.push('0');
    }
    text.push(']');
    let error = parse_str(&text).unwrap_err();
    assert!(error.message().contains("too many"));
}

#[test]
fn pretty_output_is_sorted_and_reparsable() {
    let value = parse_str(&valid_document()).unwrap();
    let pretty = to_string_pretty(&value);
    assert!(pretty.starts_with("{\n  \"enabled\""));
    let reparsed = parse_str(&pretty).unwrap();
    assert_eq!(reparsed, value);
    assert!(pretty.contains("\"seed\": 991"));
}

#[test]
fn null_members_and_empty_arrays_survive() {
    let value = parse_str(r#"{"a":[],"b":{},"c":null}"#).unwrap();
    assert!(value.get("a").unwrap().as_array().unwrap().is_empty());
    assert!(value.get("b").unwrap().as_object().unwrap().is_empty());
    assert!(value.get("c").unwrap().is_null());
    assert_eq!(to_string(&value), r#"{"a":[],"b":{},"c":null}"#);
}

#[test]
fn numeric_edges_are_stable() {
    for (text, expected) in [
        ("0", 0.0),
        ("-0", -0.0),
        ("9007199254740992", 9_007_199_254_740_992.0),
        ("-12.5", -12.5),
        ("6.02e23", 6.02e23),
    ] {
        let value = parse_str(text).unwrap();
        assert_eq!(value.as_f64(), Some(expected));
        assert!(parse_str(&to_string(&value)).is_ok());
    }
}

#[test]
fn reconstructed_value_is_typed() {
    let mut object = Value::object();
    assert!(object.insert("n", Value::Number(3.0)));
    assert!(object.insert("s", Value::String("x".into())));
    assert_eq!(object.get("n").and_then(Value::as_u64), Some(3));
    assert_eq!(object.get("s").and_then(Value::as_str), Some("x"));
    assert_eq!(object.type_name(), "object");
}
