//! Minimal dependency-free RFC-8259 JSON parser and serializer (Agent 4).
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(BTreeMap<String, Value>),
}

impl Value {
    /// Parses an RFC-8259 JSON document with UTF-16 surrogate decoding and a depth cap of 64.
    pub fn parse(src: &str) -> Result<Self, String> {
        let mut p = Parser {
            src,
            bytes: src.as_bytes(),
            pos: 0,
        };
        let val = p.parse_value(0)?;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return Err(format!("trailing content at byte offset {}", p.pos));
        }
        Ok(val)
    }

    /// Serializes this value into deterministic RFC-8259 JSON text.
    pub fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out);
        out
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Object(m) => m.get(key),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    #[allow(clippy::float_cmp)]
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Self::Number(n)
                if n.is_finite()
                    && n.fract() == 0.0
                    && (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&n) =>
            {
                Some(n as i64)
            }
            _ => None,
        }
    }

    #[allow(clippy::float_cmp)]
    pub fn as_u64(&self) -> Option<u64> {
        match *self {
            Self::Number(n)
                if n.is_finite()
                    && n.fract() == 0.0
                    && (0.0..18_446_744_073_709_551_616.0).contains(&n) =>
            {
                Some(n as u64)
            }
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Self::Array(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match *self {
            Self::Bool(b) => Some(b),
            _ => None,
        }
    }

    fn write_json(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Number(n) if !n.is_finite() => out.push_str("null"),
            Self::Number(n) if n.is_sign_negative() && *n >= 0.0 => out.push('0'),
            Self::Number(n) => {
                let _ = write!(out, "{n}");
            }
            Self::String(s) => write_escaped_str(s, out),
            Self::Array(items) => {
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    v.write_json(out);
                }
                out.push(']');
            }
            Self::Object(map) => {
                out.push('{');
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_escaped_str(k, out);
                    out.push(':');
                    v.write_json(out);
                }
                out.push('}');
            }
        }
    }
}

fn write_escaped_str(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while matches!(self.bytes.get(self.pos), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<Value, String> {
        self.skip_ws();
        match self.bytes.get(self.pos).copied() {
            None => Err("unexpected end of JSON".into()),
            Some(b'n') => self.eat(b"null", Value::Null),
            Some(b't') => self.eat(b"true", Value::Bool(true)),
            Some(b'f') => self.eat(b"false", Value::Bool(false)),
            Some(b'"') => self.parse_string().map(Value::String),
            Some(b'[') => self.parse_array(depth),
            Some(b'{') => self.parse_object(depth),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(b) => Err(format!("unexpected byte 0x{b:02x} at {}", self.pos)),
        }
    }

    fn eat(&mut self, lit: &[u8], val: Value) -> Result<Value, String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(format!("invalid literal at {}", self.pos))
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<Value, String> {
        if depth >= MAX_DEPTH {
            return Err("JSON nesting depth exceeds 64".into());
        }
        self.pos += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.parse_value(depth + 1)?);
            self.skip_ws();
            match self.bytes.get(self.pos).copied() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(format!("expected ',' or ']' at {}", self.pos)),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<Value, String> {
        if depth >= MAX_DEPTH {
            return Err("JSON nesting depth exceeds 64".into());
        }
        self.pos += 1;
        self.skip_ws();
        let mut map = BTreeMap::new();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(Value::Object(map));
        }
        loop {
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(format!("expected key at {}", self.pos));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err(format!("expected ':' at {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_value(depth + 1)?;
            map.insert(key, val);
            self.skip_ws();
            match self.bytes.get(self.pos).copied() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(map));
                }
                _ => return Err(format!("expected ',' or '}}' at {}", self.pos)),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.pos += 1;
        let (mut out, mut start) = (String::new(), self.pos);
        loop {
            match self.bytes.get(self.pos).copied() {
                None => return Err("unterminated string".into()),
                Some(b'"') => {
                    out.push_str(&self.src[start..self.pos]);
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    out.push_str(&self.src[start..self.pos]);
                    self.pos += 1;
                    let esc = self
                        .bytes
                        .get(self.pos)
                        .copied()
                        .ok_or_else(|| "unterminated escape".to_string())?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0c'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => self.push_unicode_escape(&mut out)?,
                        _ => return Err(format!("invalid escape '\\{}'", esc as char)),
                    }
                    start = self.pos;
                }
                Some(0x00..=0x1F) => return Err(format!("control byte at {}", self.pos)),
                Some(_) => self.pos += 1,
            }
        }
    }

    fn push_unicode_escape(&mut self, out: &mut String) -> Result<(), String> {
        let u1 = self.parse_hex4()?;
        let cp = if (0xD800..=0xDBFF).contains(&u1) {
            if !self.bytes[self.pos..].starts_with(b"\\u") {
                return Err("lone high surrogate".into());
            }
            self.pos += 2;
            let u2 = self.parse_hex4()?;
            if !(0xDC00..=0xDFFF).contains(&u2) {
                return Err("invalid low surrogate".into());
            }
            0x10000 + ((u32::from(u1 - 0xD800) << 10) | u32::from(u2 - 0xDC00))
        } else if (0xDC00..=0xDFFF).contains(&u1) {
            return Err("lone low surrogate".into());
        } else {
            u32::from(u1)
        };
        out.push(char::from_u32(cp).ok_or_else(|| "invalid scalar".to_string())?);
        Ok(())
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("truncated \\uXXXX".into());
        }
        let mut val: u16 = 0;
        for &b in &self.bytes[self.pos..self.pos + 4] {
            let d = match b {
                b'0'..=b'9' => u16::from(b - b'0'),
                b'a'..=b'f' => u16::from(b - b'a' + 10),
                b'A'..=b'F' => u16::from(b - b'A' + 10),
                _ => return Err("non-hex in \\uXXXX".into()),
            };
            val = (val << 4) | d;
        }
        self.pos += 4;
        Ok(val)
    }

    fn parse_number(&mut self) -> Result<Value, String> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        match self.bytes.get(self.pos).copied() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                    return Err("leading zero".into());
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(format!("invalid number at {start}")),
        }
        if self.bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            if !matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                return Err("missing fraction".into());
            }
            while matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                return Err("missing exponent".into());
            }
            while matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let n: f64 = self.src[start..self.pos]
            .parse()
            .map_err(|_| "bad number".to_string())?;
        if !n.is_finite() {
            return Err("non-finite number".into());
        }
        Ok(Value::Number(n))
    }
}

#[cfg(test)]
mod tests {
    use super::Value;

    #[test]
    fn parses_escapes_and_surrogate_pairs() {
        let raw = r#"{"s":"a\tb\nc\/d\\e\"f\b\f\u0041\uD83D\uDE80"}"#;
        let v = Value::parse(raw).expect("valid escapes");
        assert_eq!(
            v.get("s").and_then(Value::as_str),
            Some("a\tb\nc/d\\e\"f\x08\x0cA🚀")
        );
    }

    #[test]
    fn enforces_nesting_depth_cap_64() {
        let ok = format!("{}1{}", "[".repeat(64), "]".repeat(64));
        assert!(Value::parse(&ok).is_ok());
        let bad = format!("{}1{}", "[".repeat(65), "]".repeat(65));
        assert!(Value::parse(&bad).is_err());
    }

    #[test]
    fn rejects_invalid_syntax() {
        for bad in [
            "",
            "01",
            "1.",
            "[1,]",
            r#"{"a":1} extra"#,
            r#""\uD800""#,
            r#""\uDC00""#,
            "\"a\nb\"",
        ] {
            assert!(Value::parse(bad).is_err(), "expected error for {bad:?}");
        }
    }

    #[test]
    fn round_trips_primitives_and_collections() {
        let raw = r#"{"arr":[null,true,false,-42,3.5],"ok":1,"txt":"hi \"there\""}"#;
        let parsed = Value::parse(raw).expect("valid json");
        assert_eq!(parsed.get("ok").and_then(Value::as_i64), Some(1));
        assert_eq!(parsed.get("ok").and_then(Value::as_u64), Some(1));
        assert_eq!(
            parsed.get("arr").and_then(Value::as_array).map(|a| a.len()),
            Some(5)
        );
        assert_eq!(
            parsed
                .get("arr")
                .and_then(Value::as_array)
                .and_then(|a| a.get(1))
                .and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            Value::parse(&parsed.to_json_string()).expect("reparse"),
            parsed
        );
    }
}
