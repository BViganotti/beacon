//! Property tests for deterministic JSON construction and serialization.

use beacon_core::rng::Rng;
use beacon_json::{parse_str, to_string, to_string_pretty, Value};

fn random_string(rng: &mut Rng) -> String {
    let alphabet = "abcXYZ0123 é☃\\\"\n\t";
    let chars: Vec<char> = alphabet.chars().collect();
    let length = rng.below(18) as usize;
    (0..length)
        .map(|_| chars[rng.below(chars.len() as u64) as usize])
        .collect()
}

fn random_value(rng: &mut Rng, depth: usize) -> Value {
    if depth >= 4 {
        return match rng.below(4) {
            0 => Value::Null,
            1 => Value::Bool(rng.chance(0.5)),
            2 => Value::Number((rng.next_u64() % 10_000) as f64 / 4.0),
            _ => Value::from(random_string(rng)),
        };
    }
    match rng.below(6) {
        0 => Value::Null,
        1 => Value::Bool(rng.chance(0.5)),
        2 => Value::Number(((rng.next_u64() % 2_000_000) as f64 - 1_000_000.0) / 7.0),
        3 => Value::from(random_string(rng)),
        4 => {
            let count = rng.below(6) as usize;
            Value::Array((0..count).map(|_| random_value(rng, depth + 1)).collect())
        }
        _ => {
            let count = rng.below(6) as usize;
            let mut object = Value::object();
            for _ in 0..count {
                object.insert(random_string(rng), random_value(rng, depth + 1));
            }
            object
        }
    }
}

#[test]
fn one_thousand_random_values_roundtrip() {
    let mut rng = Rng::new(0x5E71_A11E);
    for _ in 0..1000 {
        let value = random_value(&mut rng, 0);
        let compact = to_string(&value);
        let reparsed = parse_str(&compact).expect("serialized value parses");
        assert_eq!(reparsed, value);
        assert_eq!(to_string(&reparsed), compact, "serialization not stable");
        let pretty = to_string_pretty(&value);
        let reparsed_pretty = parse_str(&pretty).expect("pretty value parses");
        assert_eq!(reparsed_pretty, value);
    }
}

#[test]
fn objects_with_the_same_members_serialize_identically() {
    let mut first = Value::object();
    first.insert("z", Value::from(1u32));
    first.insert("a", Value::from(2u32));
    first.insert("m", Value::Null);
    let mut second = Value::object();
    second.insert("a", Value::from(2u32));
    second.insert("m", Value::Null);
    second.insert("z", Value::from(1u32));
    assert_eq!(to_string(&first), to_string(&second));
    assert_eq!(to_string(&first), r#"{"a":2,"m":null,"z":1}"#);
}

#[test]
fn non_finite_numbers_never_produce_invalid_output() {
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let text = to_string(&Value::Number(value));
        assert_eq!(text, "null");
        assert!(parse_str(&text).is_ok());
    }
}

#[test]
fn deeply_nested_constructs_degrade_without_panicking() {
    let mut value = Value::Null;
    for _ in 0..1000 {
        value = Value::Array(vec![value]);
    }
    assert_eq!(to_string(&value), "null");
    assert_eq!(to_string_pretty(&value), "null");
    assert_eq!(
        beacon_json::try_to_string(&value),
        Err(beacon_json::WriteError::TooDeep)
    );
}

#[test]
fn unicode_and_control_roundtrip() {
    for text in [
        "hello",
        "héllo ☃ 😀",
        "line\nbreak\tand\rreturn",
        "quote\" and backslash\\",
        "\u{0000}\u{0001}\u{001f}",
    ] {
        let value = Value::from(text);
        let reparsed = parse_str(&to_string(&value)).unwrap();
        assert_eq!(reparsed.as_str(), Some(text));
    }
}
