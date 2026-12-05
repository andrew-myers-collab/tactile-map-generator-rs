//! Layout and checks: scale, spacing rules TAC001-TAC006 and TAC009, and label placement.

use crate::braille::{preset, translate, Dots};
use crate::geometry::{self as g, Pt, Rect};
use crate::json::fmt_g;
use crate::plan::{Finding, Plan};

// Map constants in mm (choices of the original project).
pub const MARGIN: f64 = 10.0;
pub const SYMBOL_SIZE: f64 = 8.0;
pub const MIN_FEATURE: f64 = 3.0;
pub const MAX_ROOMS: usize = 12;
pub const MAX_SYMBOLS: usize = 10;

/// Check options. `scale` overrides the plan scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub preset: String,
    pub plate: (f64, f64),
    pub scale: Option<f64>,
    pub min_gap: f64,
}

impl Default for Options {
    fn default() -> Options {
        Options { preset: "ada-2010".to_string(), plate: (280.0, 215.0), scale: None, min_gap: 3.0 }
    }
}

impl Options {
    pub fn dots(&self) -> Dots {
        preset(&self.preset).unwrap_or_else(|| preset("ada-2010").unwrap())
    }

    /// Height of the braille title line.
    pub fn title_h(&self) -> f64 {
        let d = self.dots();
        d.line_pitch + d.base
    }
}

/// One plan segment on the map (mm).
#[derive(Clone, Debug)]
pub struct Segment {
    pub kind: String,
    pub line: usize,
    pub index: usize,
    pub p: Pt,
    pub q: Pt,
}

/// A placed room label: the text used, its cells, and the braille block box.
#[derive(Clone, Debug)]
pub struct Label {
    pub room: String,
    pub text: String,
    pub cells: Vec<u8>,
    pub raw: Rect,
}

/// The result of the checks and the layout.
#[derive(Clone, Debug)]
pub struct Analysis {
    pub plan: Option<Plan>,
    pub opts: Options,
    pub findings: Vec<Finding>,
    pub scale: Option<f64>,
    pub segments: Vec<Segment>,
    pub symbols: Vec<(String, Pt)>,
    pub labels: Vec<Label>,
    pub key: Vec<(String, String)>,
    pub title_cells: Vec<u8>,
}

impl Analysis {
    pub fn errors(&self) -> usize {
        self.findings.iter().filter(|f| f.is_error()).count()
    }

    pub fn warnings(&self) -> usize {
        self.findings.iter().filter(|f| !f.is_error()).count()
    }

    /// Area for the drawing: inside the margin and below the title line.
    pub fn drawing_area(&self) -> Rect {
        let (w, h) = self.opts.plate;
        (MARGIN, MARGIN, w - MARGIN, h - MARGIN - self.opts.title_h())
    }
}

/// Braille block of one line: (width, height) in mm.
pub fn label_size(n_cells: usize, d: &Dots) -> (f64, f64) {
    (n_cells as f64 * d.cell_pitch, 2.0 * d.dot_pitch + d.base)
}

pub fn symbol_box(c: Pt) -> Rect {
    let h = SYMBOL_SIZE / 2.0;
    (c.0 - h, c.1 - h, c.0 + h, c.1 + h)
}

fn grow(r: Rect, gap: f64) -> Rect {
    (r.0 - gap, r.1 - gap, r.2 + gap, r.3 + gap)
}

/// Try the centered box, then 8 offsets (N, S, E, W, NE, NW, SE, SW). Returns the braille block box.
pub fn place_label(n_cells: usize, anchor: Pt, res: &Analysis, placed: &[Rect]) -> Option<Rect> {
    let gap = res.opts.min_gap;
    let (w, h) = label_size(n_cells, &res.opts.dots());
    let (gw, gh) = (w + 2.0 * gap, h + 2.0 * gap);
    let (ox, oy) = (gw / 2.0 + gap, gh / 2.0 + gap);
    let offsets: [Pt; 9] =
        [(0.0, 0.0), (0.0, oy), (0.0, -oy), (ox, 0.0), (-ox, 0.0), (ox, oy), (-ox, oy), (ox, -oy), (-ox, -oy)];
    let area = res.drawing_area();
    for (dx, dy) in offsets.iter() {
        let (cx, cy) = (anchor.0 + dx, anchor.1 + dy);
        let raw = (cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0);
        let grown = grow(raw, gap);
        if !g::box_inside(grown, area) {
            continue;
        }
        if res.segments.iter().any(|s| g::box_segment_distance(raw, s.p, s.q) < gap) {
            continue;
        }
        if placed.iter().any(|other| g::boxes_overlap(grown, *other)) {
            continue;
        }
        if res.symbols.iter().any(|(_, c)| g::boxes_overlap(grown, symbol_box(*c))) {
            continue;
        }
        return Some(raw);
    }
    None
}

fn mid(a: Pt, b: Pt) -> Pt {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

/// TAC003 short segments, TAC002 close lines, TAC006 crowded symbols.
fn check_spacing(res: &Analysis) -> Vec<Finding> {
    let gap = res.opts.min_gap;
    let segs = &res.segments;
    let mut out: Vec<Finding> = Vec::new();
    for s in segs.iter() {
        let length = g::segment_distance(s.p, s.p, s.q, s.q).0;
        if length < MIN_FEATURE {
            out.push(Finding::new(
                "TAC003",
                format!("{} segment {:.1} mm long (min {:.1})", s.kind, length, MIN_FEATURE),
                Some(mid(s.p, s.q)),
            ));
        }
    }
    for i in 0..segs.len() {
        for j in i + 1..segs.len() {
            let (a, b) = (&segs[i], &segs[j]);
            let adjacent = a.kind == b.kind && a.line == b.line && (a.index as i64 - b.index as i64).abs() == 1;
            if adjacent {
                continue; // adjacent segments of one polyline
            }
            let (d, c1, c2) = g::segment_distance(a.p, a.q, b.p, b.q);
            if g::TOUCH < d && d < gap {
                out.push(Finding::new("TAC002", format!("lines {:.1} mm apart (need {:.1})", d, gap), Some(mid(c1, c2))));
            }
        }
    }
    for (n, (kind, c)) in res.symbols.iter().enumerate() {
        let b = symbol_box(*c);
        if segs.iter().any(|s| g::box_segment_distance(b, s.p, s.q) < gap) {
            out.push(Finding::new("TAC006", format!("{} symbol is closer than {:.1} mm to a line", kind, gap), Some(*c)));
        }
        for (kind2, c2) in res.symbols[n + 1..].iter() {
            if g::box_distance(b, symbol_box(*c2)) < gap {
                out.push(Finding::new(
                    "TAC006",
                    format!("{} and {} symbols are closer than {:.1} mm", kind, kind2, gap),
                    Some(*c),
                ));
            }
        }
    }
    out
}

/// Place room labels in input order; fall back to the abbreviation (TAC004) or report TAC005.
fn place_rooms(plan: &Plan, res: &mut Analysis, origin: Pt, scale: f64) {
    let mut placed: Vec<Rect> = Vec::new();
    let gap = res.opts.min_gap;
    for room in plan.rooms.iter() {
        let anchor = g::to_map(room.at, origin, scale, MARGIN);
        let n_label = translate(&room.label).map(|c| c.len()).unwrap_or(0);
        let mut raw = place_label(n_label, anchor, res, &placed);
        let mut text = room.label.clone();
        if raw.is_none() {
            if let Some(abbr) = &room.abbr {
                let n_abbr = translate(abbr).map(|c| c.len()).unwrap_or(0);
                raw = place_label(n_abbr, anchor, res, &placed);
                text = abbr.clone();
                if raw.is_some() {
                    res.key.push((abbr.clone(), room.label.clone()));
                    res.findings.push(Finding::new(
                        "TAC004",
                        format!("label '{}' replaced by '{}' (see key)", room.label, abbr),
                        Some(anchor),
                    ));
                }
            }
        }
        match raw {
            None => {
                let why = if room.abbr.is_some() {
                    "and its abbreviation do not fit"
                } else {
                    "does not fit and has no abbr"
                };
                res.findings.push(Finding::new("TAC005", format!("label '{}' {}", room.label, why), Some(anchor)));
            }
            Some(r) => {
                placed.push(grow(r, gap));
                let cells = translate(&text).unwrap_or_default();
                res.labels.push(Label { room: room.label.clone(), text, cells, raw: r });
            }
        }
    }
}

/// Run all checks and the label placement. Input findings (TAC007, TAC008) come first.
pub fn analyze(plan: Option<Plan>, opts: Options, findings: Vec<Finding>) -> Analysis {
    let mut res = Analysis {
        plan: None,
        opts,
        findings,
        scale: None,
        segments: Vec::new(),
        symbols: Vec::new(),
        labels: Vec::new(),
        key: Vec::new(),
        title_cells: Vec::new(),
    };
    let plan = match plan {
        Some(p) => p,
        None => return res,
    };
    if res.errors() == 0 {
        layout(&plan, &mut res);
    }
    res.plan = Some(plan);
    res
}

fn layout(plan: &Plan, res: &mut Analysis) {
    let mut pts: Vec<Pt> = Vec::new();
    for line in plan.walls.iter().chain(plan.routes.iter()) {
        pts.extend(line.iter().copied());
    }
    pts.extend(plan.rooms.iter().map(|r| r.at));
    pts.extend(plan.symbols.iter().map(|s| s.at));
    let xmin = pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let ymin = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let xmax = pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    let ymax = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    let (dx, dy) = (xmax - xmin, ymax - ymin);
    let (w, h) = res.opts.plate;
    let title_h = res.opts.title_h();
    let given = res.opts.scale.or(plan.scale);
    let scale = match given {
        Some(s) => s,
        None => g::fit_scale(w, h, MARGIN, dx, dy, title_h),
    };
    res.scale = Some(scale);
    let need_w = dx * scale + 2.0 * MARGIN;
    let need_h = dy * scale + 2.0 * MARGIN + title_h;
    if given.is_some() && (need_w > w + 1e-9 || need_h > h + 1e-9) {
        res.findings.push(Finding::new(
            "TAC001",
            format!(
                "drawing needs {:.1} x {:.1} mm at scale {} mm/m; plate is {} x {} mm",
                need_w,
                need_h,
                fmt_g(scale),
                fmt_g(w),
                fmt_g(h)
            ),
            None,
        ));
    } else if scale < 0.5 {
        res.findings.push(Finding::new("TAC001", "plan is too large to fit the plate at 0.5 mm/m".to_string(), None));
    }
    if !plan.title.is_empty() {
        res.title_cells = translate(&plan.title).unwrap_or_default();
        let tw = label_size(res.title_cells.len(), &res.opts.dots()).0;
        if tw > w - 2.0 * MARGIN {
            res.findings.push(Finding::new(
                "TAC001",
                format!("title needs {:.1} mm; plate allows {} mm", tw, fmt_g(w - 2.0 * MARGIN)),
                None,
            ));
        }
    }
    if res.errors() > 0 {
        return;
    }
    let origin = (xmin, ymin);
    for (kind, lines) in [("wall", &plan.walls), ("route", &plan.routes)].iter() {
        for (n, line) in lines.iter().enumerate() {
            let mp: Vec<Pt> = line.iter().map(|p| g::to_map(*p, origin, scale, MARGIN)).collect();
            for i in 0..mp.len().saturating_sub(1) {
                res.segments.push(Segment { kind: kind.to_string(), line: n, index: i, p: mp[i], q: mp[i + 1] });
            }
        }
    }
    res.symbols = plan.symbols.iter().map(|s| (s.kind.clone(), g::to_map(s.at, origin, scale, MARGIN))).collect();
    let spacing = check_spacing(res);
    res.findings.extend(spacing);
    if plan.rooms.len() > MAX_ROOMS || plan.symbols.len() > MAX_SYMBOLS {
        res.findings.push(Finding::new(
            "TAC009",
            format!(
                "{} room labels and {} symbols (limits {} and {}); map may be cluttered",
                plan.rooms.len(),
                plan.symbols.len(),
                MAX_ROOMS,
                MAX_SYMBOLS
            ),
            None,
        ));
    }
    place_rooms(plan, res, origin, scale);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;
    use crate::plan::validate;

    const BOX: &str = "[[0,0],[20,0],[20,14],[0,14],[0,0]]";

    /// Build a plan like the helper of the original tests: a 20 x 14 m box, scale 10.
    fn run(walls: &str, routes: &str, rooms: &str, symbols: &str, scale: &str) -> Analysis {
        let text = format!(
            "{{\"title\": \"Test\", \"walls\": {}, \"routes\": {}, \"rooms\": {}, \"symbols\": {}, \"scale\": {}}}",
            walls, routes, rooms, symbols, scale
        );
        let (plan, findings) = validate(&parse(&text).unwrap());
        analyze(plan, Options::default(), findings)
    }

    fn box_with(extra: &str) -> String {
        if extra.is_empty() {
            format!("[{}]", BOX)
        } else {
            format!("[{}, {}]", BOX, extra)
        }
    }

    fn codes(res: &Analysis) -> Vec<String> {
        res.findings.iter().map(|f| f.code.clone()).collect()
    }

    fn center(r: Rect) -> Pt {
        ((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0)
    }

    #[test]
    fn tac001_given_scale_too_big() {
        let res = run(&box_with(""), "[]", "[]", "[]", "50");
        assert_eq!(codes(&res), vec!["TAC001"]);
        assert!(res.findings[0].text().contains("plate is 280 x 215 mm"));
    }

    #[test]
    fn tac001_does_not_fire_at_fit_scale() {
        let res = run(&box_with(""), "[]", "[]", "[]", "null");
        assert!(codes(&res).is_empty());
        assert_eq!(res.scale, Some(13.0)); // min(260/20, 183.35/14) = 13.0
    }

    #[test]
    fn tac002_close_parallel_walls() {
        let res = run(&box_with("[[2,2],[8,2]], [[2,2.15],[8,2.15]]"), "[]", "[]", "[]", "10");
        assert_eq!(codes(&res), vec!["TAC002"]);
        assert_eq!(res.findings[0].text(),
                   "TAC002 error: lines 1.5 mm apart (need 3.0) near (30.0, 30.8) mm on the map");
    }

    #[test]
    fn tac002_wall_and_route() {
        let res = run(&box_with(""), "[[[2,0.2],[10,0.2]]]", "[]", "[]", "10");
        assert!(codes(&res).contains(&"TAC002".to_string()));
    }

    #[test]
    fn tac002_not_for_adjacent_or_touching() {
        let res = run(&box_with("[[5,5],[10,5.1],[5,5.2]]"), "[]", "[]", "[]", "10");
        assert!(!codes(&res).contains(&"TAC002".to_string()));
        let res = run(&box_with("[[8,0],[8,6]], [[8,6],[14,6]], [[3,3],[6,3]], [[6,3],[6,8]]"), "[]", "[]", "[]", "10");
        assert!(codes(&res).is_empty());
    }

    #[test]
    fn tac003_short_segment() {
        let res = run(&box_with("[[5,5],[5,5.2]]"), "[]", "[]", "[]", "10");
        assert_eq!(codes(&res), vec!["TAC003"]);
        assert_eq!(res.findings[0].severity(), "warning");
    }

    #[test]
    fn tac004_abbreviation_used() {
        let walls = box_with("[[14,10],[20,10]], [[14,10],[14,14]]");
        let res = run(&walls, "[]", "[{\"label\": \"Storage Closet\", \"at\": [17, 12], \"abbr\": \"sc\"}]", "[]", "10");
        assert_eq!(codes(&res), vec!["TAC004"]);
        assert_eq!(res.key, vec![("sc".to_string(), "Storage Closet".to_string())]);
        assert_eq!(res.labels[0].text, "sc");
    }

    #[test]
    fn tac005_no_fit() {
        let walls = box_with("[[18,12.5],[20,12.5]], [[18,12.5],[18,14]]");
        let res = run(&walls, "[]", "[{\"label\": \"Storage Closet\", \"at\": [19, 13.25], \"abbr\": \"stc\"}]", "[]", "10");
        assert_eq!(codes(&res), vec!["TAC005"]);
        assert!(res.labels.is_empty() && res.key.is_empty());
    }

    #[test]
    fn tac005_missing_abbr() {
        let walls = box_with("[[14,10],[20,10]], [[14,10],[14,14]]");
        let res = run(&walls, "[]", "[{\"label\": \"Storage Closet\", \"at\": [17, 12]}]", "[]", "10");
        assert_eq!(codes(&res), vec!["TAC005"]);
        assert!(res.findings[0].message.contains("has no abbr"));
    }

    #[test]
    fn tac006_symbol_near_wall_and_symbol() {
        let res = run(&box_with(""), "[]", "[]", "[{\"type\": \"stairs\", \"at\": [0.3, 5]}]", "10");
        assert_eq!(codes(&res), vec!["TAC006"]);
        let res = run(&box_with(""), "[]", "[]",
                      "[{\"type\": \"stairs\", \"at\": [5, 5]}, {\"type\": \"elevator\", \"at\": [5.5, 5]}]", "10");
        assert_eq!(codes(&res), vec!["TAC006"]);
    }

    #[test]
    fn tac009_clutter() {
        let mut syms: Vec<String> = Vec::new();
        for i in 0..11 {
            let x = 1.5 + 1.5 * (i % 6) as f64;
            let y = 2.0 + 3.0 * (i / 6) as f64;
            syms.push(format!("{{\"type\": \"stairs\", \"at\": [{}, {}]}}", x, y));
        }
        let res = run(&box_with(""), "[]", "[]", &format!("[{}]", syms.join(", ")), "10");
        assert_eq!(codes(&res), vec!["TAC009"]);
    }

    #[test]
    fn clean_plan_has_no_findings() {
        let res = run(&box_with(""), "[]", "[{\"label\": \"Lobby\", \"at\": [10, 7]}]",
                      "[{\"type\": \"entrance\", \"at\": [3, 3]}]", "10");
        assert!(codes(&res).is_empty());
        assert_eq!(center(res.labels[0].raw), (110.0, 80.0));
    }

    #[test]
    fn placement_offset_and_order() {
        let res = run(&box_with("[[2,6.8],[18,6.8]]"), "[]", "[{\"label\": \"Lobby\", \"at\": [10, 7]}]", "[]", "10");
        let c = center(res.labels[0].raw);
        assert!((c.0 - 110.0).abs() < 1e-9 && c.1 > 80.0);
        let rooms = "[{\"label\": \"Beta\", \"at\": [10, 7.6]}, {\"label\": \"Alpha\", \"at\": [10, 7]}]";
        let res = run(&box_with(""), "[]", rooms, "[]", "10");
        assert!((center(res.labels[0].raw).1 - 86.0).abs() < 1e-9);
    }

    #[test]
    fn options_override_scale() {
        let (plan, _) = validate(&parse(&format!("{{\"walls\": [{}], \"scale\": 10}}", BOX)).unwrap());
        let mut opts = Options::default();
        opts.scale = Some(5.0);
        assert_eq!(analyze(plan, opts, Vec::new()).scale, Some(5.0));
    }
}
