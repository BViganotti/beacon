//! Malformed-input hardening for scenario and JSON parsing.

use beacon_core::rng::Rng;
use beacon_json::{parse, to_string};
use beacon_sim::scenario::BUILTIN_DOCS;
use beacon_sim::Scenario;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[test]
fn one_thousand_malformed_scenarios_never_panic() {
    let base = BUILTIN_DOCS[0].1.as_bytes();
    let mut rng = Rng::new(0x5CE_11A1);
    let alphabet = b"{}[]\",:0123456789.-eEtruefalsenull \n\t\\u";
    let mut accepted = 0u32;
    for index in 0..1000u64 {
        let mut bytes = base.to_vec();
        for _ in 0..(1 + rng.below(7)) {
            if bytes.is_empty() {
                break;
            }
            let position = rng.below(bytes.len() as u64) as usize;
            match rng.below(4) {
                0 => {
                    bytes.remove(position);
                }
                1 => {
                    bytes[position] = alphabet[rng.below(alphabet.len() as u64) as usize];
                }
                2 => {
                    bytes.insert(
                        position,
                        alphabet[rng.below(alphabet.len() as u64) as usize],
                    );
                }
                _ => {
                    bytes.truncate(position.max(1));
                }
            }
        }
        let result = catch_unwind(AssertUnwindSafe(|| Scenario::from_json(&bytes)));
        match result {
            Ok(Ok(scenario)) => {
                accepted += 1;
                scenario.validate().unwrap_or_else(|error| {
                    panic!("case {index} accepted invalid scenario: {error}")
                });
            }
            Ok(Err(error)) => assert!(!error.to_string().is_empty()),
            Err(_) => panic!("scenario parser panicked on case {index}"),
        }
    }
    assert!(
        accepted < 1000,
        "the mutation corpus produced only valid documents"
    );
}

#[test]
fn one_thousand_random_scenario_documents_never_panic() {
    let mut rng = Rng::new(0xD0C5_CEA1);
    let alphabet = b"{}[]\",:0123456789.-eEtruefalsenull \n\t";
    let mut accepted = 0u32;
    for _ in 0..1000 {
        let length = rng.below(400) as usize;
        let mut bytes = Vec::with_capacity(length);
        for _ in 0..length {
            bytes.push(alphabet[rng.below(alphabet.len() as u64) as usize]);
        }
        match catch_unwind(AssertUnwindSafe(|| Scenario::from_json(&bytes))) {
            Ok(Ok(scenario)) => {
                accepted += 1;
                scenario
                    .validate()
                    .expect("accepted scenario must validate");
            }
            Ok(Err(_)) => {}
            Err(_) => panic!("scenario parser panicked on random document"),
        }
    }
    assert!(accepted < 1000);
}

#[test]
fn one_thousand_malformed_json_documents_never_panic() {
    let base = BUILTIN_DOCS[0].1.as_bytes();
    let mut rng = Rng::new(0x1057_A102);
    for _ in 0..1000 {
        let mut bytes = base.to_vec();
        for _ in 0..(1 + rng.below(5)) {
            if bytes.is_empty() {
                break;
            }
            let position = rng.below(bytes.len() as u64) as usize;
            match rng.below(3) {
                0 => {
                    bytes[position] = rng.below(256) as u8;
                }
                1 => {
                    bytes.remove(position);
                }
                _ => bytes.truncate(position.max(1)),
            }
        }
        match catch_unwind(AssertUnwindSafe(|| parse(&bytes))) {
            Ok(Ok(value)) => {
                let text = to_string(&value);
                parse(text.as_bytes()).expect("re-serialized value parses");
            }
            Ok(Err(error)) => assert!(!error.message().is_empty()),
            Err(_) => panic!("json parser panicked"),
        }
    }
}

#[test]
fn deeply_nested_and_oversized_inputs_fail_without_panic() {
    let mut nested = String::new();
    for _ in 0..10_000 {
        nested.push('[');
    }
    nested.push('0');
    for _ in 0..10_000 {
        nested.push(']');
    }
    assert!(Scenario::from_json(nested.as_bytes()).is_err());
    let huge = vec![b' '; beacon_core::limits::MAX_SCENARIO_BYTES + 1];
    assert!(Scenario::from_json(&huge).is_err());
    let oversized_string = format!(
        "\"{}\"",
        "x".repeat(beacon_core::limits::MAX_STRING_BYTES + 10)
    );
    assert!(parse(oversized_string.as_bytes()).is_err());
}

#[test]
fn empty_and_non_object_documents_fail_cleanly() {
    for bytes in [
        &b""[..],
        b"null",
        b"[]",
        b"42",
        b"true",
        b"{}",
        b"{\"nodes\":null}",
        b"{\"nodes\":[]}",
    ] {
        assert!(Scenario::from_json(bytes).is_err(), "accepted {bytes:?}");
    }
}
