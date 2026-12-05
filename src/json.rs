//! Small JSON reader and writer with the number and text formats of the original tool.

/// One JSON value. Objects keep the key order of the input.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// An integer literal: its value and its text.
    Int(f64, String),
    Float(f64),
    Str(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    /// Make an integer value.
    pub fn int(n: i64) -> Value {
        Value::Int(n as f64, n.to_string())
    }

    /// Look up a key of an object. The last duplicate key wins.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(items) => {
                let mut found: Option<&Value> = None;
                for (k, v) in items.iter() {
                    if k == key {
                        found = Some(v);
                    }
                }
                found
            }
            _ => None,
        }
    }

    /// The number of an Int or Float value (not a Bool).
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(v, _) => Some(*v),
            Value::Float(v) => Some(*v),
            _ => None,
        }
    }

    /// The items of an array.
    pub fn as_array(&self) -> Option<&Vec<Value>> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- reader

struct Reader {
    chars: Vec<char>,
    pos: usize,
}

/// Parse JSON text. The error text has the form "Expecting value: line 1 column 1 (char 0)".
pub fn parse(text: &str) -> Result<Value, String> {
    let mut r = Reader { chars: text.chars().collect(), pos: 0 };
    r.skip_ws();
    let start = r.pos;
    let value = match r.value()? {
        Some(v) => v,
        None => return Err(r.error("Expecting value", start)),
    };
    r.skip_ws();
    if r.pos != r.chars.len() {
        return Err(r.error("Extra data", r.pos));
    }
    Ok(value)
}

impl Reader {
    fn error(&self, msg: &str, pos: usize) -> String {
        let mut line = 1;
        let mut last_nl: Option<usize> = None;
        for i in 0..pos.min(self.chars.len()) {
            if self.chars[i] == '\n' {
                line += 1;
                last_nl = Some(i);
            }
        }
        let col = match last_nl {
            Some(n) => pos - n,
            None => pos + 1,
        };
        format!("{}: line {} column {} (char {})", msg, line, col, pos)
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c == ' ' || c == '\t' || c == '\n' || c == '\r' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn starts_with(&self, word: &str) -> bool {
        let mut i = self.pos;
        for c in word.chars() {
            if self.chars.get(i) != Some(&c) {
                return false;
            }
            i += 1;
        }
        true
    }

    /// Read one value at the current position. Ok(None) means "no value starts here".
    fn value(&mut self) -> Result<Option<Value>, String> {
        let c = match self.peek() {
            Some(c) => c,
            None => return Ok(None),
        };
        match c {
            '"' => {
                let s = self.string()?;
                Ok(Some(Value::Str(s)))
            }
            '{' => self.object().map(Some),
            '[' => self.array().map(Some),
            _ => {
                let words: [(&str, Value); 6] = [
                    ("null", Value::Null),
                    ("true", Value::Bool(true)),
                    ("false", Value::Bool(false)),
                    ("NaN", Value::Float(f64::NAN)),
                    ("Infinity", Value::Float(f64::INFINITY)),
                    ("-Infinity", Value::Float(f64::NEG_INFINITY)),
                ];
                for (word, v) in words.iter() {
                    if self.starts_with(word) {
                        self.pos += word.chars().count();
                        return Ok(Some(v.clone()));
                    }
                }
                Ok(self.number())
            }
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.pos - start
    }

    /// Number grammar: -?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?
    fn number(&mut self) -> Option<Value> {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.pos += 1;
        }
        match self.peek() {
            Some('0') => self.pos += 1,
            Some(c) if c.is_ascii_digit() => {
                self.digits();
            }
            _ => {
                self.pos = start;
                return None;
            }
        }
        let mut is_float = false;
        if self.peek() == Some('.') {
            let save = self.pos;
            self.pos += 1;
            if self.digits() == 0 {
                self.pos = save;
            } else {
                is_float = true;
            }
        }
        if self.peek() == Some('e') || self.peek() == Some('E') {
            let save = self.pos;
            self.pos += 1;
            if self.peek() == Some('+') || self.peek() == Some('-') {
                self.pos += 1;
            }
            if self.digits() == 0 {
                self.pos = save;
            } else {
                is_float = true;
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        let v: f64 = text.parse().unwrap_or(0.0);
        if is_float {
            Some(Value::Float(v))
        } else {
            Some(Value::Int(v, text))
        }
    }

    fn string(&mut self) -> Result<String, String> {
        let start = self.pos;
        self.pos += 1; // opening quote
        let mut out = String::new();
        loop {
            let c = match self.peek() {
                Some(c) => c,
                None => return Err(self.error("Unterminated string starting at", start)),
            };
            if c == '"' {
                self.pos += 1;
                return Ok(out);
            }
            if (c as u32) < 0x20 {
                return Err(self.error("Invalid control character at", self.pos));
            }
            if c != '\\' {
                out.push(c);
                self.pos += 1;
                continue;
            }
            let esc_pos = self.pos;
            let e = match self.chars.get(self.pos + 1) {
                Some(e) => *e,
                None => return Err(self.error("Unterminated string starting at", start)),
            };
            self.pos += 2;
            match e {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let first = match self.hex4() {
                        Some(u) => u,
                        None => return Err(self.error("Invalid \\uXXXX escape", esc_pos + 1)),
                    };
                    let mut code = first;
                    if (0xD800..0xDC00).contains(&first) && self.starts_with("\\u") {
                        let save = self.pos;
                        self.pos += 2;
                        match self.hex4() {
                            Some(second) if (0xDC00..0xE000).contains(&second) => {
                                code = 0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00);
                            }
                            _ => self.pos = save,
                        }
                    }
                    out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                }
                _ => return Err(self.error("Invalid \\escape", esc_pos)),
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        if self.pos + 4 > self.chars.len() {
            return None;
        }
        let text: String = self.chars[self.pos..self.pos + 4].iter().collect();
        let v = u32::from_str_radix(&text, 16).ok()?;
        if !text.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        self.pos += 4;
        Some(v)
    }

    fn object(&mut self) -> Result<Value, String> {
        self.pos += 1; // '{'
        let mut items: Vec<(String, Value)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.pos += 1;
            return Ok(Value::Object(items));
        }
        loop {
            if self.peek() != Some('"') {
                return Err(self.error("Expecting property name enclosed in double quotes", self.pos));
            }
            let key = self.string()?;
            self.skip_ws();
            if self.peek() != Some(':') {
                return Err(self.error("Expecting ':' delimiter", self.pos));
            }
            self.pos += 1;
            self.skip_ws();
            let at = self.pos;
            let v = match self.value()? {
                Some(v) => v,
                None => return Err(self.error("Expecting value", at)),
            };
            items.push((key, v));
            self.skip_ws();
            match self.peek() {
                Some('}') => {
                    self.pos += 1;
                    return Ok(Value::Object(items));
                }
                Some(',') => {
                    let comma = self.pos;
                    self.pos += 1;
                    self.skip_ws();
                    if self.peek() == Some('}') {
                        return Err(self.error("Illegal trailing comma before end of object", comma));
                    }
                }
                _ => return Err(self.error("Expecting ',' delimiter", self.pos)),
            }
        }
    }

    fn array(&mut self) -> Result<Value, String> {
        self.pos += 1; // '['
        let mut items: Vec<Value> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            let at = self.pos;
            let v = match self.value()? {
                Some(v) => v,
                None => return Err(self.error("Expecting value", at)),
            };
            items.push(v);
            self.skip_ws();
            match self.peek() {
                Some(']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                Some(',') => {
                    let comma = self.pos;
                    self.pos += 1;
                    self.skip_ws();
                    if self.peek() == Some(']') {
                        return Err(self.error("Illegal trailing comma before end of array", comma));
                    }
                }
                _ => return Err(self.error("Expecting ',' delimiter", self.pos)),
            }
        }
    }
}

// ---------------------------------------------------------------- writer

/// Write a value with the given indent, in the layout of Python json.dumps(indent=n).
pub fn to_pretty(v: &Value, indent: usize) -> String {
    let mut out = String::new();
    write_value(v, indent, 0, &mut out);
    out
}

fn write_value(v: &Value, indent: usize, level: usize, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(_, text) => out.push_str(text),
        Value::Float(f) => out.push_str(&json_float(*f)),
        Value::Str(s) => out.push_str(&json_string(s)),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('\n');
                out.push_str(&" ".repeat(indent * (level + 1)));
                write_value(item, indent, level + 1, out);
            }
            out.push('\n');
            out.push_str(&" ".repeat(indent * level));
            out.push(']');
        }
        Value::Object(items) => {
            if items.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (k, item)) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('\n');
                out.push_str(&" ".repeat(indent * (level + 1)));
                out.push_str(&json_string(k));
                out.push_str(": ");
                write_value(item, indent, level + 1, out);
            }
            out.push('\n');
            out.push_str(&" ".repeat(indent * level));
            out.push('}');
        }
    }
}

/// A JSON string with ASCII-only output (non-ASCII as \uXXXX).
pub fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf).iter() {
                    out.push_str(&format!("\\u{:04x}", unit));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A float as JSON writes it (NaN and Infinity as Python writes them).
pub fn json_float(f: f64) -> String {
    if f.is_nan() {
        return "NaN".to_string();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    py_float_repr(f)
}

/// The shortest text that reads back as the same float, in the style of Python repr().
pub fn py_float_repr(f: f64) -> String {
    if f.is_nan() {
        return "nan".to_string();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".to_string() } else { "-inf".to_string() };
    }
    if f == 0.0 {
        return if f.is_sign_negative() { "-0.0".to_string() } else { "0.0".to_string() };
    }
    let a = f.abs();
    if (1e-4..1e16).contains(&a) {
        let s = format!("{}", f);
        if s.contains('.') {
            s
        } else {
            s + ".0"
        }
    } else {
        // Rust gives "1e100" or "1.5e-5"; Python gives "1e+100" or "1.5e-05".
        let s = format!("{:e}", f);
        let parts: Vec<&str> = s.split('e').collect();
        let exp: i32 = parts.get(1).and_then(|e| e.parse().ok()).unwrap_or(0);
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{}e{}{:02}", parts[0], sign, exp.abs())
    }
}

/// Python format(x, "g"): 6 significant digits, trailing zeros removed.
pub fn fmt_g(x: f64) -> String {
    if x.is_nan() {
        return "nan".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".to_string() } else { "-inf".to_string() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0".to_string() } else { "0".to_string() };
    }
    let sci = format!("{:.5e}", x);
    let parts: Vec<&str> = sci.split('e').collect();
    let exp: i32 = parts.get(1).and_then(|e| e.parse().ok()).unwrap_or(0);
    if !(-4..6).contains(&exp) {
        let mant = trim_zeros(parts[0]);
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{}e{}{:02}", mant, sign, exp.abs())
    } else {
        let prec = (5 - exp) as usize;
        trim_zeros(&format!("{:.*}", prec, x))
    }
}

fn trim_zeros(s: &str) -> String {
    if !s.contains('.') {
        return s.to_string();
    }
    let t = s.trim_end_matches('0');
    let t = t.trim_end_matches('.');
    t.to_string()
}

/// Python round(x, n) for n decimals (round half to even on the exact value).
pub fn round_to(x: f64, n: usize) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{:.*}", n, x).parse().unwrap_or(x)
}

/// Python repr() of a text value.
pub fn py_str_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::new();
    out.push(quote);
    for c in s.chars() {
        let code = c as u32;
        if c == '\\' {
            out.push_str("\\\\");
        } else if c == quote {
            out.push('\\');
            out.push(c);
        } else if c == '\n' {
            out.push_str("\\n");
        } else if c == '\r' {
            out.push_str("\\r");
        } else if c == '\t' {
            out.push_str("\\t");
        } else if code < 0x20 || (0x7f..0xa1).contains(&code) {
            out.push_str(&format!("\\x{:02x}", code));
        } else {
            out.push(c);
        }
    }
    out.push(quote);
    out
}

/// Python repr() of a value that came from JSON.
pub fn py_repr(v: &Value) -> String {
    match v {
        Value::Null => "None".to_string(),
        Value::Bool(b) => if *b { "True".to_string() } else { "False".to_string() },
        Value::Int(f, text) => {
            if *f == 0.0 {
                "0".to_string()
            } else {
                text.clone()
            }
        }
        Value::Float(f) => py_float_repr(*f),
        Value::Str(s) => py_str_repr(s),
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(py_repr).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::Object(items) => {
            let parts: Vec<String> =
                items.iter().map(|(k, x)| format!("{}: {}", py_str_repr(k), py_repr(x))).collect();
            format!("{{{}}}", parts.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_keeps_key_order_and_int_text() {
        let v = parse("{\"b\": 1, \"a\": [2.5, true, null]}").unwrap();
        match &v {
            Value::Object(items) => {
                assert_eq!(items[0].0, "b");
                assert_eq!(items[1].0, "a");
            }
            _ => panic!("not an object"),
        }
        assert_eq!(v.get("b"), Some(&Value::Int(1.0, "1".to_string())));
        assert_eq!(py_repr(v.get("a").unwrap()), "[2.5, True, None]");
    }

    #[test]
    fn parse_errors_match_python_text() {
        assert_eq!(parse("").unwrap_err(), "Expecting value: line 1 column 1 (char 0)");
        assert_eq!(parse("{\"a\" 1}").unwrap_err(), "Expecting ':' delimiter: line 1 column 6 (char 5)");
        assert_eq!(parse("[1,]").unwrap_err(), "Illegal trailing comma before end of array: line 1 column 3 (char 2)");
        assert_eq!(parse("[1 2]").unwrap_err(), "Expecting ',' delimiter: line 1 column 4 (char 3)");
        assert_eq!(parse("{\"a\":1}x").unwrap_err(), "Extra data: line 1 column 8 (char 7)");
        assert_eq!(parse("{1:2}").unwrap_err(),
                   "Expecting property name enclosed in double quotes: line 1 column 2 (char 1)");
        assert_eq!(parse("\"abc").unwrap_err(), "Unterminated string starting at: line 1 column 1 (char 0)");
        assert_eq!(parse("{\n  \"walls\": [1,\n  -]}").unwrap_err(), "Expecting value: line 3 column 3 (char 19)");
        assert_eq!(parse("[01]").unwrap_err(), "Expecting ',' delimiter: line 1 column 3 (char 2)");
    }

    #[test]
    fn float_formats() {
        assert_eq!(py_float_repr(280.0), "280.0");
        assert_eq!(py_float_repr(30.75), "30.75");
        assert_eq!(py_float_repr(1e100), "1e+100");
        assert_eq!(py_float_repr(1.5e-5), "1.5e-05");
        assert_eq!(fmt_g(280.0), "280");
        assert_eq!(fmt_g(12.5), "12.5");
        assert_eq!(fmt_g(1234567.0), "1.23457e+06");
        assert_eq!(round_to(30.754, 2), 30.75);
        assert_eq!(json_string("caf\u{e9} \"x\""), "\"caf\\u00e9 \\\"x\\\"\"");
        assert_eq!(py_str_repr("it's"), "\"it's\"");
    }

    #[test]
    fn pretty_layout() {
        let v = Value::Object(vec![
            ("a".to_string(), Value::Array(vec![Value::Float(1.0), Value::int(2)])),
            ("b".to_string(), Value::Array(vec![])),
        ]);
        assert_eq!(to_pretty(&v, 2), "{\n  \"a\": [\n    1.0,\n    2\n  ],\n  \"b\": []\n}");
    }
}
