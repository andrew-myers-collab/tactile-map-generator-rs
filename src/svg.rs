//! The SVG subset import: a small XML reader and the conversion to a raw plan (TAC007, TAC008).

use crate::geometry::Pt;
use crate::json::{round_to, Value};
use crate::plan::Finding;

/// One XML element. `text` is the text before the first child; `tail` is the text after the element.
#[derive(Clone, Debug, Default)]
pub struct Element {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Element>,
    pub tail: String,
}

impl Element {
    pub fn get(&self, name: &str) -> Option<&str> {
        for (k, v) in self.attrs.iter() {
            if k == name {
                return Some(v.as_str());
            }
        }
        None
    }

    /// All text inside the element, children included.
    pub fn all_text(&self) -> String {
        let mut out = self.text.clone();
        for c in self.children.iter() {
            out.push_str(&c.all_text());
            out.push_str(&c.tail);
        }
        out
    }

    /// The tag without a namespace prefix.
    pub fn local_name(&self) -> String {
        match self.tag.rfind(':') {
            Some(i) => self.tag[i + 1..].to_string(),
            None => self.tag.clone(),
        }
    }
}

// ---------------------------------------------------------------- XML reader

struct Xml {
    chars: Vec<char>,
    pos: usize,
}

/// Parse an XML document into its root element. Errors look like "mismatched tag: line 1, column 7".
pub fn parse_xml(text: &str) -> Result<Element, String> {
    let mut x = Xml { chars: text.chars().collect(), pos: 0 };
    if x.peek() == Some('\u{feff}') {
        x.pos += 1;
    }
    x.misc()?;
    if x.pos >= x.chars.len() {
        return Err(x.error("no element found", x.pos));
    }
    if x.peek() != Some('<') {
        return Err(x.error("syntax error", x.pos));
    }
    let root = x.element()?;
    x.misc()?;
    if x.pos < x.chars.len() {
        return Err(x.error("junk after document element", x.pos));
    }
    Ok(root)
}

fn is_name_char(c: char) -> bool {
    !(c.is_whitespace() || c == '/' || c == '>' || c == '=' || c == '<' || c == '"' || c == '\'' || c == '&')
}

impl Xml {
    fn error(&self, msg: &str, pos: usize) -> String {
        let mut line = 1;
        let mut col = 0;
        for i in 0..pos.min(self.chars.len()) {
            if self.chars[i] == '\n' {
                line += 1;
                col = 0;
            } else {
                col += 1;
            }
        }
        format!("{}: line {}, column {}", msg, line, col)
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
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

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c == ' ' || c == '\t' || c == '\n' || c == '\r' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    /// Move past the end marker; error when it is missing.
    fn skip_past(&mut self, end: &str) -> Result<(), String> {
        let start = self.pos;
        while self.pos < self.chars.len() {
            if self.starts_with(end) {
                self.pos += end.chars().count();
                return Ok(());
            }
            self.pos += 1;
        }
        Err(self.error("unclosed token", start))
    }

    /// Skip white space, comments, processing instructions and a DOCTYPE outside the root.
    fn misc(&mut self) -> Result<(), String> {
        loop {
            self.skip_ws();
            if self.starts_with("<?") {
                self.skip_past("?>")?;
            } else if self.starts_with("<!--") {
                self.skip_past("-->")?;
            } else if self.starts_with("<!DOCTYPE") {
                let start = self.pos;
                let mut depth = 0;
                loop {
                    match self.peek() {
                        None => return Err(self.error("unclosed token", start)),
                        Some('[') => depth += 1,
                        Some(']') => depth -= 1,
                        Some('>') if depth <= 0 => {
                            self.pos += 1;
                            break;
                        }
                        _ => {}
                    }
                    self.pos += 1;
                }
            } else {
                return Ok(());
            }
        }
    }

    fn name(&mut self) -> Result<String, String> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if is_name_char(c) {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(self.error("not well-formed (invalid token)", start));
        }
        Ok(self.chars[start..self.pos].iter().collect())
    }

    /// Read an entity reference at '&' and return its text.
    fn entity(&mut self) -> Result<String, String> {
        let start = self.pos;
        let mut end = self.pos + 1;
        while end < self.chars.len() && self.chars[end] != ';' && end - start < 12 {
            end += 1;
        }
        if end >= self.chars.len() || self.chars[end] != ';' {
            return Err(self.error("not well-formed (invalid token)", start));
        }
        let body: String = self.chars[start + 1..end].iter().collect();
        let text = match body.as_str() {
            "amp" => "&".to_string(),
            "lt" => "<".to_string(),
            "gt" => ">".to_string(),
            "quot" => "\"".to_string(),
            "apos" => "'".to_string(),
            _ => {
                let code = if let Some(hex) = body.strip_prefix("#x") {
                    u32::from_str_radix(hex, 16).ok()
                } else if let Some(dec) = body.strip_prefix('#') {
                    dec.parse::<u32>().ok()
                } else {
                    return Err(self.error("undefined entity", start));
                };
                match code.and_then(char::from_u32) {
                    Some(c) => c.to_string(),
                    None => return Err(self.error("reference to invalid character number", start)),
                }
            }
        };
        self.pos = end + 1;
        Ok(text)
    }

    fn attr_value(&mut self) -> Result<String, String> {
        let quote = match self.peek() {
            Some(q) if q == '"' || q == '\'' => q,
            _ => return Err(self.error("not well-formed (invalid token)", self.pos)),
        };
        self.pos += 1;
        let mut out = String::new();
        loop {
            match self.peek() {
                None => return Err(self.error("unclosed token", self.pos)),
                Some(c) if c == quote => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some('<') => return Err(self.error("not well-formed (invalid token)", self.pos)),
                Some('&') => {
                    let t = self.entity()?;
                    out.push_str(&t);
                }
                Some(c) => {
                    // XML attribute normalization: tab, CR and LF become spaces.
                    out.push(if c == '\t' || c == '\n' || c == '\r' { ' ' } else { c });
                    self.pos += 1;
                }
            }
        }
    }

    /// Read one element at '<', with its children.
    fn element(&mut self) -> Result<Element, String> {
        self.pos += 1; // '<'
        let mut el = Element::default();
        el.tag = self.name()?;
        loop {
            let before = self.pos;
            self.skip_ws();
            if self.starts_with("/>") {
                self.pos += 2;
                return Ok(el);
            }
            if self.peek() == Some('>') {
                self.pos += 1;
                break;
            }
            if self.pos >= self.chars.len() {
                return Err(self.error("unclosed token", self.pos));
            }
            if self.pos == before {
                return Err(self.error("not well-formed (invalid token)", self.pos));
            }
            let name_pos = self.pos;
            let name = self.name()?;
            self.skip_ws();
            if self.peek() != Some('=') {
                return Err(self.error("not well-formed (invalid token)", self.pos));
            }
            self.pos += 1;
            self.skip_ws();
            let value = self.attr_value()?;
            if el.get(&name).is_some() {
                return Err(self.error("duplicate attribute", name_pos));
            }
            el.attrs.push((name, value));
        }
        // Content up to the end tag.
        loop {
            if self.pos >= self.chars.len() {
                return Err(self.error("no element found", self.pos));
            }
            if self.starts_with("</") {
                self.pos += 2;
                let name_pos = self.pos;
                let name = self.name()?;
                if name != el.tag {
                    return Err(self.error("mismatched tag", name_pos));
                }
                self.skip_ws();
                if self.peek() != Some('>') {
                    return Err(self.error("not well-formed (invalid token)", self.pos));
                }
                self.pos += 1;
                return Ok(el);
            }
            if self.starts_with("<!--") {
                self.skip_past("-->")?;
                continue;
            }
            if self.starts_with("<?") {
                self.skip_past("?>")?;
                continue;
            }
            if self.starts_with("<![CDATA[") {
                self.pos += 9;
                let start = self.pos;
                self.skip_past("]]>")?;
                let data: String = self.chars[start..self.pos - 3].iter().collect();
                add_text(&mut el, &data);
                continue;
            }
            if self.peek() == Some('<') {
                let child = self.element()?;
                el.children.push(child);
                continue;
            }
            if self.peek() == Some('&') {
                let t = self.entity()?;
                add_text(&mut el, &t);
                continue;
            }
            let c = self.peek().unwrap_or(' ');
            add_text(&mut el, &c.to_string());
            self.pos += 1;
        }
    }
}

/// Add character data to an element: to its text before the first child, else to the last child's tail.
fn add_text(el: &mut Element, data: &str) {
    match el.children.last_mut() {
        Some(last) => last.tail.push_str(data),
        None => el.text.push_str(data),
    }
}

// ---------------------------------------------------------------- SVG subset

const STRUCTURAL: [&str; 5] = ["svg", "g", "title", "desc", "metadata"];

/// Length of a number match at position i: [-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?
fn number_at(c: &[char], i: usize) -> usize {
    let mut j = i;
    if j < c.len() && (c[j] == '+' || c[j] == '-') {
        j += 1;
    }
    let int_start = j;
    while j < c.len() && c[j].is_ascii_digit() {
        j += 1;
    }
    if j > int_start {
        if j < c.len() && c[j] == '.' {
            j += 1;
            while j < c.len() && c[j].is_ascii_digit() {
                j += 1;
            }
        }
    } else if j + 1 < c.len() && c[j] == '.' && c[j + 1].is_ascii_digit() {
        j += 1;
        while j < c.len() && c[j].is_ascii_digit() {
            j += 1;
        }
    } else {
        return 0;
    }
    if j < c.len() && (c[j] == 'e' || c[j] == 'E') {
        let mut k = j + 1;
        if k < c.len() && (c[k] == '+' || c[k] == '-') {
            k += 1;
        }
        let exp_start = k;
        while k < c.len() && c[k].is_ascii_digit() {
            k += 1;
        }
        if k > exp_start {
            j = k;
        }
    }
    j - i
}

/// Every number in a text, left to right.
pub fn numbers(text: &str) -> Vec<f64> {
    let c: Vec<char> = text.chars().collect();
    let mut out: Vec<f64> = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let n = number_at(&c, i);
        if n == 0 {
            i += 1;
            continue;
        }
        let s: String = c[i..i + n].iter().collect();
        out.push(s.parse::<f64>().unwrap_or(0.0));
        i += n;
    }
    out
}

/// First number of an attribute, or 0.
fn attr_num(el: &Element, name: &str) -> f64 {
    numbers(el.get(name).unwrap_or("0")).first().copied().unwrap_or(0.0)
}

struct Scan {
    findings: Vec<Finding>,
    lines: Vec<(bool, Vec<Pt>)>,
    rooms: Vec<(String, Pt, Option<String>)>,
    title: String,
}

/// Visit an element, then its children, in document order.
fn visit(el: &Element, st: &mut Scan) {
    handle(el, st);
    for child in el.children.iter() {
        visit(child, st);
    }
}

fn handle(el: &Element, st: &mut Scan) {
    let tag = el.local_name();
    if el.get("transform").is_some() {
        st.findings.push(Finding::new("TAC007", format!("SVG <{}> has a transform attribute (not supported)", tag), None));
        return;
    }
    if tag == "title" && st.title.is_empty() {
        st.title = el.text.trim().to_string();
    }
    if STRUCTURAL.contains(&tag.as_str()) {
        return;
    }
    let route = el.get("class").unwrap_or("").split_whitespace().any(|w| w == "route")
        || el.get("stroke-dasharray").is_some();
    let pts: Vec<Pt> = match tag.as_str() {
        "line" => vec![(attr_num(el, "x1"), attr_num(el, "y1")), (attr_num(el, "x2"), attr_num(el, "y2"))],
        "polyline" | "polygon" => {
            let nums = numbers(el.get("points").unwrap_or(""));
            let mut pts: Vec<Pt> = Vec::new();
            let mut i = 0;
            while i + 1 < nums.len() {
                pts.push((nums[i], nums[i + 1]));
                i += 2;
            }
            if tag == "polygon" && !pts.is_empty() {
                let first = pts[0];
                pts.push(first);
            }
            pts
        }
        "rect" => {
            let (x, y) = (attr_num(el, "x"), attr_num(el, "y"));
            let (w, h) = (attr_num(el, "width"), attr_num(el, "height"));
            vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]
        }
        "text" => {
            let abbr = el.get("data-abbr").map(|a| a.to_string());
            st.rooms.push((el.all_text().trim().to_string(), (attr_num(el, "x"), attr_num(el, "y")), abbr));
            return;
        }
        _ => {
            st.findings.push(Finding::new("TAC008", format!("SVG element <{}> is not supported (skipped)", tag), None));
            return;
        }
    };
    st.lines.push((route, pts));
}

fn point_value(x: f64, y: f64) -> Value {
    Value::Array(vec![Value::Float(x), Value::Float(y)])
}

/// Convert SVG text to a raw plan (JSON value) and its findings. None when the SVG is not well-formed.
pub fn import_svg(text: &str, units_per_m: f64) -> (Option<Value>, Vec<Finding>) {
    let root = match parse_xml(text) {
        Ok(r) => r,
        Err(e) => {
            return (None, vec![Finding::new("TAC007", format!("SVG is not well-formed: {}", e), None)]);
        }
    };
    let mut st = Scan { findings: Vec::new(), lines: Vec::new(), rooms: Vec::new(), title: String::new() };
    visit(&root, &mut st);
    let mut ymax = f64::NEG_INFINITY;
    for (_, pts) in st.lines.iter() {
        for p in pts.iter() {
            ymax = ymax.max(p.1);
        }
    }
    for (_, at, _) in st.rooms.iter() {
        ymax = ymax.max(at.1);
    }
    if ymax == f64::NEG_INFINITY {
        ymax = 0.0;
    }
    // SVG is Y down; plans are Y up.
    let u = units_per_m;
    let conv = |p: Pt| point_value(round_to(p.0 / u, 4), round_to((ymax - p.1) / u, 4));
    let mut walls: Vec<Value> = Vec::new();
    let mut routes: Vec<Value> = Vec::new();
    for (route, pts) in st.lines.iter() {
        let line = Value::Array(pts.iter().map(|p| conv(*p)).collect());
        if *route {
            routes.push(line);
        } else {
            walls.push(line);
        }
    }
    let mut rooms: Vec<Value> = Vec::new();
    for (label, at, abbr) in st.rooms.iter() {
        let mut room = vec![("label".to_string(), Value::Str(label.clone())), ("at".to_string(), conv(*at))];
        if let Some(a) = abbr {
            if !a.is_empty() {
                room.push(("abbr".to_string(), Value::Str(a.clone())));
            }
        }
        rooms.push(Value::Object(room));
    }
    let data = Value::Object(vec![
        ("title".to_string(), Value::Str(st.title.clone())),
        ("walls".to_string(), Value::Array(walls)),
        ("routes".to_string(), Value::Array(routes)),
        ("rooms".to_string(), Value::Array(rooms)),
        ("symbols".to_string(), Value::Array(Vec::new())),
    ]);
    (Some(data), st.findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = "xmlns=\"http://www.w3.org/2000/svg\"";

    fn codes(f: &[Finding]) -> Vec<String> {
        f.iter().map(|x| x.code.clone()).collect()
    }

    #[test]
    fn each_element_type() {
        let text = format!("<svg {}><title>T</title><line x1=\"0\" y1=\"0\" x2=\"100\" y2=\"0\"/>\
            <polyline points=\"0,0 50,50\" class=\"route\"/><polygon points=\"0,0 10,0 10,10\"/>\
            <rect x=\"0\" y=\"0\" width=\"200\" height=\"100\"/><text x=\"20\" y=\"30\" data-abbr=\"ab\">Ab</text></svg>", NS);
        let (data, f) = import_svg(&text, 100.0);
        assert!(f.is_empty());
        let data = data.unwrap();
        assert_eq!(data.get("title"), Some(&Value::Str("T".to_string())));
        let walls = data.get("walls").unwrap().as_array().unwrap();
        assert_eq!(walls.len(), 3);
        assert_eq!(walls[1].as_array().unwrap().len(), 4); // polygon closed
        assert_eq!(walls[2].as_array().unwrap().len(), 5); // rect closed
        assert_eq!(data.get("routes").unwrap().as_array().unwrap().len(), 1);
        let room = &data.get("rooms").unwrap().as_array().unwrap()[0];
        assert_eq!(room.get("at"), Some(&point_value(0.2, 0.7)));
        assert_eq!(room.get("abbr"), Some(&Value::Str("ab".to_string())));
    }

    #[test]
    fn units_per_meter_and_y_flip() {
        let text = format!("<svg {}><line x1=\"0\" y1=\"0\" x2=\"200\" y2=\"400\"/></svg>", NS);
        let (data, _) = import_svg(&text, 200.0);
        let walls = data.unwrap().get("walls").unwrap().clone();
        assert_eq!(walls, Value::Array(vec![Value::Array(vec![point_value(0.0, 2.0), point_value(1.0, 0.0)])]));
    }

    #[test]
    fn tac007_transform_and_tac008_unknown() {
        let text = format!("<svg {}><g transform=\"scale(2)\"><line x1=\"0\" y1=\"0\" x2=\"9\" y2=\"0\"/></g>\
            <circle r=\"5\"/></svg>", NS);
        let (data, f) = import_svg(&text, 100.0);
        assert_eq!(codes(&f), vec!["TAC007", "TAC008"]);
        assert!(f[1].message.contains("<circle>"));
        // The child of the rejected group is still read.
        assert_eq!(data.unwrap().get("walls").unwrap().as_array().unwrap().len(), 1);
    }

    #[test]
    fn tac008_does_not_fire_on_subset() {
        let text = format!("<svg {}><desc>d</desc><g><rect width=\"5\" height=\"5\"/></g></svg>", NS);
        assert!(import_svg(&text, 100.0).1.is_empty());
    }

    #[test]
    fn xml_errors() {
        assert_eq!(parse_xml("").unwrap_err(), "no element found: line 1, column 0");
        assert_eq!(parse_xml("<svg>").unwrap_err(), "no element found: line 1, column 5");
        assert_eq!(parse_xml("<svg></g>").unwrap_err(), "mismatched tag: line 1, column 7");
        assert_eq!(parse_xml("<svg/>x").unwrap_err(), "junk after document element: line 1, column 6");
        assert_eq!(parse_xml("<svg a=1/>").unwrap_err(), "not well-formed (invalid token): line 1, column 7");
        assert_eq!(parse_xml("hello").unwrap_err(), "syntax error: line 1, column 0");
        assert_eq!(parse_xml("<svg>&foo;</svg>").unwrap_err(), "undefined entity: line 1, column 5");
        assert_eq!(parse_xml("<svg a=\"1\" a=\"2\"/>").unwrap_err(), "duplicate attribute: line 1, column 11");
    }

    #[test]
    fn number_scan() {
        assert_eq!(numbers("10,20 -3.5e1 .5 x+"), vec![10.0, 20.0, -35.0, 0.5]);
        assert_eq!(numbers("12px"), vec![12.0]);
    }
}
