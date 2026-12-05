//! Plan input: findings, JSON validation (TAC007), and file loading.

use std::fs;
use std::path::Path;

use crate::braille::translate;
use crate::geometry::Pt;
use crate::json::{self, py_repr, Value};
use crate::svg;

/// Symbol types that a plan can use.
pub const SYMBOL_TYPES: [&str; 5] = ["you_are_here", "entrance", "stairs", "elevator", "restroom"];

/// One check result. `at` is a map point in mm when the finding has a place.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub code: String,
    pub message: String,
    pub at: Option<Pt>,
}

/// Severity of a rule ID.
pub fn severity(code: &str) -> &'static str {
    match code {
        "TAC001" | "TAC002" | "TAC005" | "TAC006" | "TAC007" => "error",
        _ => "warning",
    }
}

impl Finding {
    pub fn new(code: &str, message: String, at: Option<Pt>) -> Finding {
        Finding { code: code.to_string(), message, at }
    }

    pub fn severity(&self) -> &'static str {
        severity(&self.code)
    }

    pub fn is_error(&self) -> bool {
        self.severity() == "error"
    }

    /// One report line, for example "TAC003 warning: ... near (60.0, 51.0) mm on the map".
    pub fn text(&self) -> String {
        let place = match self.at {
            Some(p) => format!(" near ({:.1}, {:.1}) mm on the map", p.0, p.1),
            None => String::new(),
        };
        format!("{} {}: {}{}", self.code, self.severity(), self.message, place)
    }

    /// The finding as a JSON object (place rounded to 2 decimals).
    pub fn to_json(&self) -> Value {
        let at = match self.at {
            Some(p) => Value::Array(vec![Value::Float(json::round_to(p.0, 2)), Value::Float(json::round_to(p.1, 2))]),
            None => Value::Null,
        };
        Value::Object(vec![
            ("code".to_string(), Value::Str(self.code.clone())),
            ("severity".to_string(), Value::Str(self.severity().to_string())),
            ("message".to_string(), Value::Str(self.message.clone())),
            ("at".to_string(), at),
        ])
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    pub label: String,
    pub at: Pt,
    pub abbr: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    pub kind: String,
    pub at: Pt,
}

/// A checked plan. Units are meters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub title: String,
    pub scale: Option<f64>,
    pub walls: Vec<Vec<Pt>>,
    pub routes: Vec<Vec<Pt>>,
    pub rooms: Vec<Room>,
    pub symbols: Vec<Symbol>,
}

fn tac007(findings: &mut Vec<Finding>, message: String) {
    findings.push(Finding::new("TAC007", message, None));
}

/// A JSON [x, y] pair of numbers (booleans do not count).
fn point(v: &Value) -> Option<Pt> {
    let items = v.as_array()?;
    if items.len() != 2 {
        return None;
    }
    let x = items[0].as_f64()?;
    let y = items[1].as_f64()?;
    Some((x, y))
}

fn text_ok(text: &str, place: &str, findings: &mut Vec<Finding>) -> bool {
    match translate(text) {
        Ok(_) => true,
        Err(e) => {
            tac007(findings, format!("{}: {}", place, e));
            false
        }
    }
}

fn polylines(data: &Value, key: &str, findings: &mut Vec<Finding>) -> Vec<Vec<Pt>> {
    let mut out: Vec<Vec<Pt>> = Vec::new();
    let items = match data.get(key) {
        None => return out,
        Some(Value::Array(items)) => items,
        Some(_) => {
            tac007(findings, format!("'{}' must be a list of polylines", key));
            return out;
        }
    };
    let one = &key[..key.len() - 1]; // "walls" -> "wall"
    for (i, line) in items.iter().enumerate() {
        let n = i + 1;
        let pts: Vec<Option<Pt>> = match line {
            Value::Array(ps) => ps.iter().map(point).collect(),
            _ => vec![None],
        };
        if pts.iter().any(|p| p.is_none()) {
            tac007(findings, format!("{} {} has a point that is not [x, y]", one, n));
        } else if pts.len() < 2 {
            tac007(findings, format!("{} {} has {} point (need 2 or more)", one, n, pts.len()));
        } else {
            out.push(pts.into_iter().flatten().collect());
        }
    }
    out
}

/// A list field that may be missing (empty list) or not a list (one bad item).
fn items_of(data: &Value, key: &str) -> Vec<Value> {
    match data.get(key) {
        None => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => vec![Value::Null],
    }
}

/// Check the plan shape. Bad parts are dropped from the plan and reported as TAC007.
pub fn validate(data: &Value) -> (Option<Plan>, Vec<Finding>) {
    let mut f: Vec<Finding> = Vec::new();
    if let Value::Object(_) = data {
    } else {
        tac007(&mut f, "plan must be a JSON object".to_string());
        return (None, f);
    }
    let mut plan = Plan::default();
    match data.get("title") {
        None => {}
        Some(Value::Str(t)) => {
            if !t.trim().is_empty() && text_ok(t, "title", &mut f) {
                plan.title = t.trim().to_string();
            }
        }
        Some(_) => tac007(&mut f, "title must be text".to_string()),
    }
    match data.get("scale") {
        None | Some(Value::Null) => {}
        Some(v) => match v.as_f64() {
            Some(s) if (2.0..=50.0).contains(&s) => plan.scale = Some(s),
            _ => tac007(&mut f, format!("scale {} is not a number from 2 to 50", py_repr(v))),
        },
    }
    plan.walls = polylines(data, "walls", &mut f);
    plan.routes = polylines(data, "routes", &mut f);
    if plan.walls.is_empty() && !f.iter().any(|x| x.message.starts_with("wall")) {
        tac007(&mut f, "plan has no walls".to_string());
    }
    for (i, room) in items_of(data, "rooms").iter().enumerate() {
        let n = i + 1;
        let at = match room.get("at").and_then(point) {
            Some(p) => p,
            None => {
                tac007(&mut f, format!("room {} needs a label and 'at' [x, y]", n));
                continue;
            }
        };
        let label = match room.get("label") {
            Some(Value::Str(s)) if !s.trim().is_empty() => s.clone(),
            _ => {
                tac007(&mut f, format!("room {} has an empty label", n));
                continue;
            }
        };
        let mut ok = text_ok(&label, &format!("room {} label", n), &mut f);
        let mut abbr: Option<String> = None;
        match room.get("abbr") {
            None | Some(Value::Null) => {}
            Some(Value::Str(a)) => {
                let a = a.trim();
                let len = a.chars().count();
                if len < 1 || len > 3 || a.contains(' ') {
                    tac007(&mut f, format!("room {} abbr must be 1 to 3 characters", n));
                    ok = false;
                } else {
                    ok = text_ok(a, &format!("room {} abbr", n), &mut f) && ok;
                    abbr = Some(a.to_string());
                }
            }
            Some(_) => {
                tac007(&mut f, format!("room {} abbr must be 1 to 3 characters", n));
                ok = false;
            }
        }
        if ok {
            plan.rooms.push(Room { label: label.trim().to_string(), at, abbr });
        }
    }
    for (i, sym) in items_of(data, "symbols").iter().enumerate() {
        let n = i + 1;
        let at = match sym.get("at").and_then(point) {
            Some(p) => p,
            None => {
                tac007(&mut f, format!("symbol {} needs 'type' and 'at' [x, y]", n));
                continue;
            }
        };
        match sym.get("type") {
            Some(Value::Str(t)) if SYMBOL_TYPES.contains(&t.as_str()) => {
                plan.symbols.push(Symbol { kind: t.clone(), at });
            }
            other => {
                let shown = match other {
                    Some(v) => py_repr(v),
                    None => "None".to_string(),
                };
                tac007(&mut f, format!("symbol {} has unknown type {}", n, shown));
            }
        }
    }
    (Some(plan), f)
}

/// Read a .json or .svg plan. Err holds the text of a read error (exit code 2).
pub fn load(path: &Path, units_per_m: f64) -> Result<(Option<Plan>, Vec<Finding>), String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {}", e, path.display()))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("not UTF-8 text: {}", path.display()))?;
    let is_svg = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase() == "svg")
        .unwrap_or(false);
    if is_svg {
        let (data, mut findings) = svg::import_svg(&text, units_per_m);
        return match data {
            None => Ok((None, findings)),
            Some(d) => {
                let (plan, more) = validate(&d);
                findings.extend(more);
                Ok((plan, findings))
            }
        };
    }
    match json::parse(&text) {
        Ok(data) => Ok(validate(&data)),
        Err(e) => Ok((None, vec![Finding::new("TAC007", format!("bad JSON: {}", e), None)])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(text: &str) -> Vec<String> {
        let data = json::parse(text).unwrap();
        validate(&data).1.into_iter().map(|f| f.code).collect()
    }

    #[test]
    fn tac007_fires_on_bad_parts() {
        let c = codes("{\"walls\": [[[0,0],[1,0]], [[1,1]]], \"symbols\": [{\"type\": \"lift\", \"at\": [1,1]}], \
                       \"rooms\": [{\"label\": \"A@\", \"at\": [1,1]}, {\"label\": \" \", \"at\": [2,2]}]}");
        assert_eq!(c, vec!["TAC007", "TAC007", "TAC007", "TAC007"]);
        assert_eq!(codes("[1, 2]"), vec!["TAC007"]);
        assert_eq!(codes("{\"walls\": [[[0,0],[1,0]]], \"scale\": 80}"), vec!["TAC007"]);
    }

    #[test]
    fn tac007_does_not_fire_on_good_plan() {
        assert!(codes("{\"title\": \"T\", \"scale\": 10, \"walls\": [[[0,0],[1,0]]], \
                       \"rooms\": [{\"label\": \"Lab\", \"at\": [0.5, 0.5], \"abbr\": \"lb\"}]}").is_empty());
    }

    #[test]
    fn no_walls_message() {
        let (_, f) = validate(&json::parse("{\"title\": \"T\"}").unwrap());
        assert_eq!(f[0].message, "plan has no walls");
        let (_, f) = validate(&json::parse("{\"scale\": true, \"walls\": []}").unwrap());
        assert_eq!(f[0].message, "scale True is not a number from 2 to 50");
    }

    #[test]
    fn finding_text_and_json() {
        let f = Finding::new("TAC002", "lines 1.5 mm apart (need 3.0)".to_string(), Some((30.0, 30.75)));
        assert_eq!(f.text(), "TAC002 error: lines 1.5 mm apart (need 3.0) near (30.0, 30.8) mm on the map");
        assert_eq!(f.to_json().get("at"), Some(&Value::Array(vec![Value::Float(30.0), Value::Float(30.75)])));
    }
}
