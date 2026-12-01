//! Deterministic JSON serialization.

use super::Value;
use beacon_core::limits::MAX_JSON_DEPTH;

/// Serialization failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// The value nesting exceeded the configured limit.
    TooDeep,
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::TooDeep => f.write_str("json value is nested too deeply"),
        }
    }
}

impl std::error::Error for WriteError {}

/// Compact JSON with sorted object keys. Non-finite numbers are written as
/// `null`; unrepresentable depth also degrades to `null` rather than panicking.
pub fn to_string(value: &Value) -> String {
    match try_to_string(value) {
        Ok(text) => text,
        Err(_) => "null".to_string(),
    }
}

/// Compact JSON, returning an error if the value is too deeply nested.
pub fn try_to_string(value: &Value) -> Result<String, WriteError> {
    let mut out = String::new();
    write_value(value, &mut out, 0, false)?;
    Ok(out)
}

/// Pretty JSON with two-space indentation and sorted object keys.
pub fn to_string_pretty(value: &Value) -> String {
    let mut out = String::new();
    if write_value(value, &mut out, 0, true).is_err() {
        return "null".to_string();
    }
    out
}

fn write_value(
    value: &Value,
    out: &mut String,
    depth: usize,
    pretty: bool,
) -> Result<(), WriteError> {
    if depth > MAX_JSON_DEPTH {
        return Err(WriteError::TooDeep);
    }
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => write_number(*n, out),
        Value::String(s) => write_string(s, out),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return Ok(());
            }
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                newline(out, depth + 1, pretty);
                write_value(item, out, depth + 1, pretty)?;
            }
            newline(out, depth, pretty);
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return Ok(());
            }
            out.push('{');
            for (index, (key, item)) in map.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                newline(out, depth + 1, pretty);
                write_string(key, out);
                out.push(':');
                if pretty {
                    out.push(' ');
                }
                write_value(item, out, depth + 1, pretty)?;
            }
            newline(out, depth, pretty);
            out.push('}');
        }
    }
    Ok(())
}

fn newline(out: &mut String, depth: usize, pretty: bool) {
    if pretty {
        out.push('\n');
        for _ in 0..depth {
            out.push_str("  ");
        }
    }
}

fn write_number(n: f64, out: &mut String) {
    if !n.is_finite() {
        out.push_str("null");
        return;
    }
    if n == 0.0 {
        out.push('0');
        return;
    }
    if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        out.push_str(&format!("{}", n as i64));
    } else {
        out.push_str(&format!("{n}"));
    }
}

fn write_string(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn obj(pairs: &[(&str, Value)]) -> Value {
        let mut map = BTreeMap::new();
        for (key, value) in pairs {
            map.insert((*key).to_string(), value.clone());
        }
        Value::Object(map)
    }

    #[test]
    fn primitives_serialize() {
        assert_eq!(to_string(&Value::Null), "null");
        assert_eq!(to_string(&Value::Bool(true)), "true");
        assert_eq!(to_string(&Value::Bool(false)), "false");
        assert_eq!(to_string(&Value::Number(1.0)), "1");
        assert_eq!(to_string(&Value::Number(-2.5)), "-2.5");
        assert_eq!(to_string(&Value::Number(0.0)), "0");
        assert_eq!(to_string(&Value::Number(-0.0)), "0");
        assert_eq!(to_string(&Value::Number(f64::NAN)), "null");
        assert_eq!(to_string(&Value::Number(f64::INFINITY)), "null");
    }

    #[test]
    fn strings_escape_controls_and_quotes() {
        assert_eq!(
            to_string(&Value::String("a\"b\\c\n\t\u{1}".into())),
            "\"a\\\"b\\\\c\\n\\t\\u0001\""
        );
        assert_eq!(
            to_string(&Value::String("héllo ☃".into())),
            "\"héllo ☃\""
        );
    }

    #[test]
    fn object_keys_are_sorted() {
        let value = obj(&[
            ("z", Value::from(1u32)),
            ("a", Value::from(2u32)),
            ("m", Value::Null),
        ]);
        assert_eq!(to_string(&value), r#"{"a":2,"m":null,"z":1}"#);
    }

    #[test]
    fn nested_arrays_and_pretty_mode() {
        let value = Value::array(vec![
            Value::from(1u32),
            Value::array(vec![Value::from(2u32), Value::from(3u32)]),
        ]);
        assert_eq!(to_string(&value), "[1,[2,3]]");
        let pretty = to_string_pretty(&value);
        assert!(pretty.contains('\n'));
        assert!(pretty.contains("  2"));
    }

    #[test]
    fn empty_containers() {
        assert_eq!(to_string(&Value::array(vec![])), "[]");
        assert_eq!(to_string(&Value::object()), "{}");
    }

    #[test]
    fn writer_depth_limit_does_not_panic() {
        let mut value = Value::Null;
        for _ in 0..(MAX_JSON_DEPTH + 10) {
            value = Value::array(vec![value]);
        }
        assert_eq!(to_string(&value), "null");
        assert_eq!(try_to_string(&value), Err(WriteError::TooDeep));
    }

    #[test]
    fn write_error_display() {
        assert!(WriteError::TooDeep.to_string().contains("deeply"));
    }
}
