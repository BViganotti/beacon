//! A strict, bounded JSON parser.
//!
//! The parser accepts standard JSON, rejects duplicate object keys, rejects
//! non-finite numbers and enforces the limits from `beacon_core::limits`.

use super::Value;
use beacon_core::limits::{
    MAX_JSON_BYTES, MAX_JSON_DEPTH, MAX_JSON_VALUES, MAX_STRING_BYTES,
};
use std::collections::BTreeMap;
use std::fmt;

/// A parse failure with the byte offset at which it was detected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    offset: usize,
    message: &'static str,
}

impl JsonError {
    fn new(offset: usize, message: &'static str) -> Self {
        Self { offset, message }
    }

    /// Byte offset into the input.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Human-readable reason.
    pub fn message(&self) -> &'static str {
        self.message
    }
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "json error at byte {}: {}", self.offset, self.message)
    }
}

impl std::error::Error for JsonError {}

/// Parse a complete JSON document from bytes. Invalid UTF-8 is rejected.
pub fn parse(input: &[u8]) -> Result<Value, JsonError> {
    if input.len() > MAX_JSON_BYTES {
        return Err(JsonError::new(0, "document exceeds size limit"));
    }
    let mut parser = Parser {
        input,
        pos: 0,
        values: 0,
    };
    parser.skip_ws();
    if parser.pos == input.len() {
        return Err(JsonError::new(0, "empty document"));
    }
    let value = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != input.len() {
        return Err(JsonError::new(parser.pos, "trailing characters"));
    }
    Ok(value)
}

/// Parse a complete JSON document from a string slice.
pub fn parse_str(input: &str) -> Result<Value, JsonError> {
    parse(input.as_bytes())
}

struct Parser<'a> {
    input: &'a [u8],
    pos: usize,
    values: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.input.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        Some(byte)
    }

    fn skip_ws(&mut self) {
        while let Some(byte) = self.peek() {
            match byte {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn note_value(&mut self) -> Result<(), JsonError> {
        self.values = self.values.saturating_add(1);
        if self.values > MAX_JSON_VALUES {
            return Err(JsonError::new(self.pos, "document has too many values"));
        }
        Ok(())
    }

    fn parse_value(&mut self, depth: usize) -> Result<Value, JsonError> {
        if depth > MAX_JSON_DEPTH {
            return Err(JsonError::new(self.pos, "nesting is too deep"));
        }
        self.note_value()?;
        let byte = self
            .peek()
            .ok_or_else(|| JsonError::new(self.pos, "expected a value"))?;
        match byte {
            b'n' => {
                self.expect_literal(b"null")?;
                Ok(Value::Null)
            }
            b't' => {
                self.expect_literal(b"true")?;
                Ok(Value::Bool(true))
            }
            b'f' => {
                self.expect_literal(b"false")?;
                Ok(Value::Bool(false))
            }
            b'"' => Ok(Value::String(self.parse_string()?)),
            b'[' => self.parse_array(depth),
            b'{' => self.parse_object(depth),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(JsonError::new(self.pos, "unexpected character")),
        }
    }

    fn expect_literal(&mut self, literal: &[u8]) -> Result<(), JsonError> {
        let end = self.pos.saturating_add(literal.len());
        if end > self.input.len() || &self.input[self.pos..end] != literal {
            return Err(JsonError::new(self.pos, "invalid literal"));
        }
        self.pos = end;
        Ok(())
    }

    fn parse_array(&mut self, depth: usize) -> Result<Value, JsonError> {
        self.bump();
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.bump();
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.parse_value(depth + 1)?);
            self.skip_ws();
            match self.bump() {
                Some(b',') => {
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        return Err(JsonError::new(self.pos, "trailing comma"));
                    }
                }
                Some(b']') => return Ok(Value::Array(items)),
                Some(_) => return Err(JsonError::new(self.pos - 1, "expected ',' or ']'")),
                None => return Err(JsonError::new(self.pos, "unterminated array")),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<Value, JsonError> {
        self.bump();
        self.skip_ws();
        let mut map = BTreeMap::new();
        if self.peek() == Some(b'}') {
            self.bump();
            return Ok(Value::Object(map));
        }
        loop {
            if self.peek() != Some(b'"') {
                return Err(JsonError::new(self.pos, "object key must be a string"));
            }
            let key_offset = self.pos;
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bump() != Some(b':') {
                return Err(JsonError::new(self.pos, "expected ':' after object key"));
            }
            self.skip_ws();
            let value = self.parse_value(depth + 1)?;
            if map.insert(key, value).is_some() {
                return Err(JsonError::new(key_offset, "duplicate object key"));
            }
            self.skip_ws();
            match self.bump() {
                Some(b',') => {
                    self.skip_ws();
                    if self.peek() == Some(b'}') {
                        return Err(JsonError::new(self.pos, "trailing comma"));
                    }
                }
                Some(b'}') => return Ok(Value::Object(map)),
                Some(_) => return Err(JsonError::new(self.pos - 1, "expected ',' or '}'")),
                None => return Err(JsonError::new(self.pos, "unterminated object")),
            }
        }
    }

    fn parse_number(&mut self) -> Result<Value, JsonError> {
        let start = self.pos;
        let mut digits = 0usize;
        if self.peek() == Some(b'-') {
            self.bump();
        }
        match self.peek() {
            Some(b'0') => {
                self.bump();
                digits += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(JsonError::new(self.pos, "leading zero in number"));
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.bump();
                    digits += 1;
                }
            }
            _ => return Err(JsonError::new(self.pos, "expected a digit")),
        }
        let mut fraction_digits = 0usize;
        if self.peek() == Some(b'.') {
            self.bump();
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.bump();
                fraction_digits += 1;
            }
            if fraction_digits == 0 {
                return Err(JsonError::new(self.pos, "expected digits after '.'"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.bump();
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.bump();
            }
            let mut exponent_digits = 0usize;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.bump();
                exponent_digits += 1;
            }
            if exponent_digits == 0 {
                return Err(JsonError::new(self.pos, "expected exponent digits"));
            }
        }
        let end = self.pos;
        if end - start > 64 {
            return Err(JsonError::new(start, "number is too long"));
        }
        if digits == 0 {
            return Err(JsonError::new(start, "expected a digit"));
        }
        let text = std::str::from_utf8(&self.input[start..end])
            .map_err(|_| JsonError::new(start, "invalid number encoding"))?;
        let value = text
            .parse::<f64>()
            .map_err(|_| JsonError::new(start, "invalid number"))?;
        if !value.is_finite() {
            return Err(JsonError::new(start, "number is not finite"));
        }
        Ok(Value::Number(value))
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        let start = self.pos;
        if self.bump() != Some(b'"') {
            return Err(JsonError::new(start, "expected a string"));
        }
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            let byte = self
                .bump()
                .ok_or_else(|| JsonError::new(start, "unterminated string"))?;
            match byte {
                b'"' => break,
                b'\\' => {
                    let escape = self
                        .bump()
                        .ok_or_else(|| JsonError::new(self.pos, "unterminated escape"))?;
                    match escape {
                        b'"' => bytes.push(b'"'),
                        b'\\' => bytes.push(b'\\'),
                        b'/' => bytes.push(b'/'),
                        b'b' => bytes.push(0x08),
                        b'f' => bytes.push(0x0c),
                        b'n' => bytes.push(b'\n'),
                        b'r' => bytes.push(b'\r'),
                        b't' => bytes.push(b'\t'),
                        b'u' => {
                            let first = self.parse_hex4()?;
                            let code = if (0xD800..=0xDBFF).contains(&first) {
                                if self.bump() != Some(b'\\') || self.bump() != Some(b'u') {
                                    return Err(JsonError::new(
                                        self.pos,
                                        "high surrogate without low surrogate",
                                    ));
                                }
                                let second = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&second) {
                                    return Err(JsonError::new(
                                        self.pos,
                                        "invalid low surrogate",
                                    ));
                                }
                                0x10000
                                    + (((first as u32 - 0xD800) << 10)
                                        | (second as u32 - 0xDC00))
                            } else if (0xDC00..=0xDFFF).contains(&first) {
                                return Err(JsonError::new(
                                    self.pos,
                                    "low surrogate without high surrogate",
                                ));
                            } else {
                                first as u32
                            };
                            let ch = char::from_u32(code).ok_or_else(|| {
                                JsonError::new(self.pos, "invalid unicode escape")
                            })?;
                            let mut encoded = [0u8; 4];
                            bytes.extend_from_slice(ch.encode_utf8(&mut encoded).as_bytes());
                        }
                        _ => return Err(JsonError::new(self.pos - 1, "invalid escape")),
                    }
                }
                0x00..=0x1f => {
                    return Err(JsonError::new(self.pos - 1, "control character in string"))
                }
                other => bytes.push(other),
            }
            if bytes.len() > MAX_STRING_BYTES {
                return Err(JsonError::new(start, "string exceeds size limit"));
            }
        }
        String::from_utf8(bytes)
            .map_err(|_| JsonError::new(start, "string is not valid UTF-8"))
    }

    fn parse_hex4(&mut self) -> Result<u16, JsonError> {
        let start = self.pos;
        if start + 4 > self.input.len() {
            return Err(JsonError::new(start, "truncated unicode escape"));
        }
        let mut value: u16 = 0;
        for i in 0..4 {
            let byte = self.input[start + i];
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => return Err(JsonError::new(start + i, "invalid hex digit")),
            };
            value = (value << 4) | digit as u16;
        }
        self.pos += 4;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use beacon_core::rng::Rng;

    #[test]
    fn parses_primitives() {
        assert_eq!(parse_str("null").unwrap(), Value::Null);
        assert_eq!(parse_str("true").unwrap(), Value::Bool(true));
        assert_eq!(parse_str("false").unwrap(), Value::Bool(false));
        assert_eq!(parse_str(" 42 ").unwrap().as_u64(), Some(42));
        assert_eq!(parse_str("-0").unwrap().as_f64(), Some(-0.0));
        assert_eq!(parse_str("1.25").unwrap().as_f64(), Some(1.25));
        assert_eq!(parse_str("1e3").unwrap().as_u64(), Some(1000));
        assert_eq!(parse_str("2E-2").unwrap().as_f64(), Some(0.02));
        assert_eq!(parse_str("\"hello\"").unwrap().as_str(), Some("hello"));
    }

    #[test]
    fn parses_escapes_and_unicode() {
        let v = parse_str(r#""a\n\t\"\\\/\b\f\r""#).unwrap();
        assert_eq!(v.as_str(), Some("a\n\t\"\\/\u{08}\u{0c}\r"));
        let v = parse_str(r#""\u0041\u00e9\uD83D\uDE00""#).unwrap();
        assert_eq!(v.as_str(), Some("Aé😀"));
        let v = parse_str("\"raw héllo ☃\"").unwrap();
        assert_eq!(v.as_str(), Some("raw héllo ☃"));
    }

    #[test]
    fn parses_nested_documents() {
        let text = r#"{"b":[1,2,{"x":true}],"a":null}"#;
        let v = parse_str(text).unwrap();
        assert_eq!(v.get("a"), Some(&Value::Null));
        assert_eq!(
            v.get("b").and_then(|b| b.at(0)).and_then(Value::as_u64),
            Some(1)
        );
        assert_eq!(
            v.get("b")
                .and_then(|b| b.at(2))
                .and_then(|o| o.get("x"))
                .and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            super::super::to_string(&v),
            r#"{"a":null,"b":[1,2,{"x":true}]}"#
        );
    }

    #[test]
    fn rejects_duplicate_keys() {
        let err = parse_str(r#"{"a":1,"a":2}"#).unwrap_err();
        assert!(err.message().contains("duplicate"));
    }

    #[test]
    fn rejects_malformed_numbers() {
        for text in [
            "01", "-", "+1", ".5", "1.", "1e", "1e+", "--1", "NaN", "Infinity",
            "1e99999", "00",
        ] {
            assert!(parse_str(text).is_err(), "accepted {text}");
        }
    }

    #[test]
    fn rejects_malformed_strings() {
        for text in [
            "\"",
            "\"\\\"",
            "\"\\u12\"",
            "\"\\uZZZZ\"",
            "\"\\uD800\"",
            "\"\\uDC00\"",
            "\"\\uD800\\u0041\"",
            "\"a\u{1}b\"",
        ] {
            assert!(parse_str(text).is_err(), "accepted {text:?}");
        }
        let bad_utf8 = [b'"', 0xff, b'"'];
        assert!(parse(&bad_utf8).is_err());
    }

    #[test]
    fn rejects_trailing_comments_and_garbage() {
        for text in [
            "[1,]",
            "{\"a\":1,}",
            "[1 2]",
            "{\"a\" 1}",
            "{a:1}",
            "null null",
            "// x",
            "1 // x",
            "",
            "   ",
            "[",
            "{",
            "\"x\"y",
        ] {
            assert!(parse_str(text).is_err(), "accepted {text:?}");
        }
    }

    #[test]
    fn enforces_depth_limit_without_stack_overflow() {
        let mut text = String::new();
        for _ in 0..(MAX_JSON_DEPTH + 5) {
            text.push('[');
        }
        text.push('0');
        for _ in 0..(MAX_JSON_DEPTH + 5) {
            text.push(']');
        }
        let err = parse_str(&text).unwrap_err();
        assert!(err.message().contains("deep"));
    }

    #[test]
    fn enforces_string_limit() {
        let mut text = String::from("\"");
        text.push_str(&"a".repeat(MAX_STRING_BYTES + 1));
        text.push('"');
        assert!(parse_str(&text).is_err());
    }

    #[test]
    fn rejects_oversized_document() {
        let text = vec![b' '; MAX_JSON_BYTES + 1];
        assert!(parse(&text).is_err());
    }

    #[test]
    fn error_display_and_offsets() {
        let err = parse_str("  @").unwrap_err();
        assert_eq!(err.offset(), 2);
        assert!(err.to_string().contains("byte 2"));
        assert!(!err.message().is_empty());
    }

    #[test]
    fn truncations_of_valid_json_never_panic() {
        let text = r#"{"name":"beacon","nodes":[{"id":1,"x":2.5},{"id":2}],"ok":true}"#;
        for end in 0..text.len() {
            let result = parse(&text.as_bytes()[..end]);
            if let Ok(value) = result {
                let again = super::super::to_string(&value);
                assert!(parse_str(&again).is_ok());
            }
        }
    }

    #[test]
    fn one_thousand_random_documents_fail_or_roundtrip() {
        let mut rng = Rng::new(0xBEA_C0DE);
        let alphabet = b"{}[]\",:0123456789.eE+-nulltruefalse \\uabcd\n\t";
        for _ in 0..1000 {
            let len = rng.below(96) as usize;
            let mut bytes = Vec::with_capacity(len);
            for _ in 0..len {
                bytes.push(alphabet[rng.below(alphabet.len() as u64) as usize]);
            }
            match parse(&bytes) {
                Ok(value) => {
                    let text = super::super::to_string(&value);
                    assert!(parse_str(&text).is_ok(), "roundtrip failed for {bytes:?}");
                }
                Err(err) => {
                    assert!(!err.message().is_empty());
                }
            }
        }
    }

    #[test]
    fn deep_documents_within_limit_parse() {
        let mut text = String::new();
        for _ in 0..MAX_JSON_DEPTH {
            text.push('[');
        }
        text.push('0');
        for _ in 0..MAX_JSON_DEPTH {
            text.push(']');
        }
        assert!(parse_str(&text).is_ok());
    }
}
