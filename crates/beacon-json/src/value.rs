//! JSON value model.
//!
//! Objects are stored in a [`BTreeMap`], so serialized output is byte-for-byte
//! deterministic regardless of insertion order. Numbers are finite `f64`
//! values; the parser rejects overflow and non-finite representations.

use std::collections::BTreeMap;
use std::fmt;

/// A JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// JSON `null`.
    Null,
    /// JSON boolean.
    Bool(bool),
    /// JSON number. Construction is allowed with any `f64`; the writer emits
    /// `null` for non-finite values so it can never produce invalid JSON.
    Number(f64),
    /// JSON string.
    String(String),
    /// JSON array.
    Array(Vec<Value>),
    /// JSON object with sorted keys.
    Object(BTreeMap<String, Value>),
}

impl Value {
    /// Construct a number value.
    pub fn number(value: f64) -> Self {
        Value::Number(value)
    }

    /// Construct a string value from anything string-like.
    pub fn string(value: impl Into<String>) -> Self {
        Value::String(value.into())
    }

    /// Construct an array value.
    pub fn array(values: Vec<Value>) -> Self {
        Value::Array(values)
    }

    /// Construct an empty object.
    pub fn object() -> Self {
        Value::Object(BTreeMap::new())
    }

    /// Stable name of the value's JSON type.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "bool",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        }
    }

    /// Borrow the boolean inside, if this is a boolean.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(v) => Some(*v),
            _ => None,
        }
    }

    /// Borrow the number inside, if this is a finite number.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Number(v) if v.is_finite() => Some(*v),
            _ => None,
        }
    }

    /// The number as `u64` when it is a non-negative integer.
    pub fn as_u64(&self) -> Option<u64> {
        let n = self.as_f64()?;
        if n >= 0.0 && n.fract() == 0.0 && n <= u64::MAX as f64 {
            Some(n as u64)
        } else {
            None
        }
    }

    /// The number as `i64` when it is an integer in range.
    pub fn as_i64(&self) -> Option<i64> {
        let n = self.as_f64()?;
        if n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
            Some(n as i64)
        } else {
            None
        }
    }

    /// The number as `usize` when it is a non-negative integer in range.
    pub fn as_usize(&self) -> Option<usize> {
        usize::try_from(self.as_u64()?).ok()
    }

    /// Borrow the string inside, if this is a string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(v) => Some(v),
            _ => None,
        }
    }

    /// Borrow the array inside, if this is an array.
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(v) => Some(v),
            _ => None,
        }
    }

    /// Borrow the object inside, if this is an object.
    pub fn as_object(&self) -> Option<&BTreeMap<String, Value>> {
        match self {
            Value::Object(v) => Some(v),
            _ => None,
        }
    }

    /// Mutable object access.
    pub fn as_object_mut(&mut self) -> Option<&mut BTreeMap<String, Value>> {
        match self {
            Value::Object(v) => Some(v),
            _ => None,
        }
    }

    /// Look up an object member.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_object()?.get(key)
    }

    /// Look up a mutable object member.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.as_object_mut()?.get_mut(key)
    }

    /// Look up an array element.
    pub fn at(&self, index: usize) -> Option<&Value> {
        self.as_array()?.get(index)
    }

    /// Insert an object member, creating the object if this value is `null`.
    /// Returns `false` when the value is neither an object nor null.
    pub fn insert(&mut self, key: impl Into<String>, value: Value) -> bool {
        if matches!(self, Value::Null) {
            *self = Value::object();
        }
        match self {
            Value::Object(map) => {
                map.insert(key.into(), value);
                true
            }
            _ => false,
        }
    }

    /// Whether the value is null.
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// Number of direct children for arrays and objects.
    pub fn len(&self) -> usize {
        match self {
            Value::Array(v) => v.len(),
            Value::Object(v) => v.len(),
            Value::String(v) => v.len(),
            _ => 0,
        }
    }

    /// Whether the value has no children.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&super::writer::to_string(self))
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Value::Bool(value)
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Value::Number(value)
    }
}

impl From<u64> for Value {
    fn from(value: u64) -> Self {
        Value::Number(value as f64)
    }
}

impl From<u32> for Value {
    fn from(value: u32) -> Self {
        Value::Number(value as f64)
    }
}

impl From<usize> for Value {
    fn from(value: usize) -> Self {
        Value::Number(value as f64)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Value::Number(value as f64)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Value::String(value.to_string())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Value::String(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessors_are_strict() {
        assert_eq!(Value::Bool(true).as_bool(), Some(true));
        assert_eq!(Value::Number(3.0).as_u64(), Some(3));
        assert_eq!(Value::Number(3.5).as_u64(), None);
        assert_eq!(Value::Number(-3.0).as_u64(), None);
        assert_eq!(Value::Number(-3.0).as_i64(), Some(-3));
        assert_eq!(Value::Number(f64::NAN).as_f64(), None);
        assert_eq!(Value::String("x".into()).as_str(), Some("x"));
        assert_eq!(Value::Null.type_name(), "null");
        assert!(Value::Null.is_null());
    }

    #[test]
    fn object_insert_creates_and_sorts() {
        let mut v = Value::Null;
        assert!(v.insert("b", Value::from(2u32)));
        assert!(v.insert("a", Value::from(1u32)));
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys, vec!["a", "b"]);
        assert_eq!(v.get("a").and_then(Value::as_u64), Some(1));
        assert_eq!(v.at(0), None);
        let mut not_object = Value::Bool(false);
        assert!(!not_object.insert("x", Value::Null));
    }

    #[test]
    fn lengths_and_emptiness() {
        assert!(Value::object().is_empty());
        assert_eq!(Value::array(vec![Value::Null, Value::Null]).len(), 2);
        assert_eq!(Value::String("abc".into()).len(), 3);
        assert_eq!(Value::Null.len(), 0);
    }

    #[test]
    fn conversions_preserve_common_values() {
        assert_eq!(Value::from(true).as_bool(), Some(true));
        assert_eq!(Value::from(7u64).as_u64(), Some(7));
        assert_eq!(Value::from(-7i64).as_i64(), Some(-7));
        assert_eq!(Value::from("x").as_str(), Some("x"));
        assert_eq!(Value::from(String::from("y")).as_str(), Some("y"));
    }
}
