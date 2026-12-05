//! Command line: check, import-svg, demo. Exit codes: 0 no errors, 1 TAC errors, 2 usage or file error.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::braille::{preset, PRESET_NAMES};
use crate::json::{self, fmt_g, py_str_repr, Value};
use crate::plan::load;
use crate::rules::{analyze, Analysis, Options};
use crate::svg::import_svg;

const USAGE: &str = "usage: tactmap {check,import-svg,demo} ...";

fn plural(n: usize, word: &str) -> String {
    format!("{} {}{}", n, word, if n == 1 { "" } else { "s" })
}

/// One line per plan, as in the demo.
pub fn summary(name: &str, res: &Analysis) -> String {
    let tail = format!("{}, {}", plural(res.errors(), "error"), plural(res.warnings(), "warning"));
    match (res.scale, &res.plan) {
        (Some(scale), Some(p)) => {
            let (w, h) = res.opts.plate;
            format!(
                "{}: scale {:.1} mm/m, plate {} x {} mm, {}, {}, {}, {} ({} in key), {}",
                name,
                scale,
                fmt_g(w),
                fmt_g(h),
                plural(p.walls.len(), "wall"),
                plural(p.routes.len(), "route"),
                plural(p.symbols.len(), "symbol"),
                plural(p.rooms.len(), "label"),
                res.key.len(),
                tail
            )
        }
        _ => format!("{}: input not usable, {}", name, tail),
    }
}

/// The text report: summary, findings, and the key.
pub fn report_text(name: &str, res: &Analysis) -> String {
    let mut lines = vec![summary(name, res)];
    for f in res.findings.iter() {
        lines.push(f.text());
    }
    if !res.key.is_empty() {
        lines.push("Key:".to_string());
        for (a, label) in res.key.iter() {
            lines.push(format!("  {} = {}", a, label));
        }
    }
    lines.join("\n") + "\n"
}

/// The JSON report, with the key order of the original.
pub fn report_json(name: &str, res: &Analysis) -> String {
    let key: Vec<Value> = res
        .key
        .iter()
        .map(|(a, label)| {
            Value::Object(vec![("abbr".to_string(), Value::Str(a.clone())), ("label".to_string(), Value::Str(label.clone()))])
        })
        .collect();
    let scale = match res.scale {
        Some(s) => Value::Float(s),
        None => Value::Null,
    };
    let doc = Value::Object(vec![
        ("plan".to_string(), Value::Str(name.to_string())),
        ("scale".to_string(), scale),
        ("plate".to_string(), Value::Array(vec![Value::Float(res.opts.plate.0), Value::Float(res.opts.plate.1)])),
        ("errors".to_string(), Value::int(res.errors() as i64)),
        ("warnings".to_string(), Value::int(res.warnings() as i64)),
        ("key".to_string(), Value::Array(key)),
        ("findings".to_string(), Value::Array(res.findings.iter().map(|f| f.to_json()).collect())),
    ]);
    json::to_pretty(&doc, 2)
}

/// Load a plan file and run the checks. Err holds a read error.
pub fn run_check(path: &Path, opts: Options) -> Result<Analysis, String> {
    let (plan, findings) = load(path, 100.0)?;
    Ok(analyze(plan, opts, findings))
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// Folder of the sample plans that the demo uses.
pub fn samples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("samples")
}

/// Check every sample and print one summary line each. The port writes no STL or SVG files.
pub fn demo(out: &mut dyn Write) -> Result<i32, String> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let entries = fs::read_dir(samples_dir()).map_err(|e| e.to_string())?;
    for entry in entries {
        let p = entry.map_err(|e| e.to_string())?.path();
        let ext = p.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        if ext == "json" || ext == "svg" {
            paths.push(p);
        }
    }
    paths.sort();
    let (mut built, mut failed) = (0, 0);
    for p in paths.iter() {
        let res = run_check(p, Options::default())?;
        let _ = writeln!(out, "{}", summary(&stem(p), &res));
        if res.errors() > 0 {
            failed += 1;
            for f in res.findings.iter() {
                let _ = writeln!(out, "    {}", f.text());
            }
        } else {
            built += 1;
        }
    }
    let _ = writeln!(out, "{} samples, {} built, {} with errors", paths.len(), built, failed);
    Ok(0)
}

/// Parsed options of `check`.
struct CheckArgs {
    plan: Option<String>,
    preset: String,
    plate: String,
    scale: Option<f64>,
    min_gap: f64,
    format: String,
}

/// A float in the forms Python float() reads (surrounding spaces allowed).
fn parse_float(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok()
}

/// Split "--name=value" into its parts.
fn split_opt(arg: &str) -> (String, Option<String>) {
    match arg.find('=') {
        Some(i) if arg.starts_with("--") => (arg[..i].to_string(), Some(arg[i + 1..].to_string())),
        _ => (arg.to_string(), None),
    }
}

/// Take the value of an option: the inline "=value" or the next argument.
fn take_value(inline: Option<String>, args: &[String], i: &mut usize, name: &str) -> Result<String, String> {
    if let Some(v) = inline {
        return Ok(v);
    }
    *i += 1;
    match args.get(*i) {
        Some(v) => Ok(v.clone()),
        None => Err(format!("argument {}: expected one argument", name)),
    }
}

fn float_value(text: &str, name: &str) -> Result<f64, String> {
    parse_float(text).ok_or_else(|| format!("argument {}: invalid float value: {}", name, py_str_repr(text)))
}

fn parse_check(args: &[String]) -> Result<CheckArgs, String> {
    let mut a = CheckArgs {
        plan: None,
        preset: "ada-2010".to_string(),
        plate: "280x215".to_string(),
        scale: None,
        min_gap: 3.0,
        format: "text".to_string(),
    };
    let mut i = 0;
    while i < args.len() {
        let (name, inline) = split_opt(&args[i]);
        match name.as_str() {
            "--preset" => a.preset = take_value(inline, args, &mut i, "--preset")?,
            "--plate" => a.plate = take_value(inline, args, &mut i, "--plate")?,
            "--scale" => {
                let v = take_value(inline, args, &mut i, "--scale")?;
                a.scale = Some(float_value(&v, "--scale")?);
            }
            "--min-gap" => {
                let v = take_value(inline, args, &mut i, "--min-gap")?;
                a.min_gap = float_value(&v, "--min-gap")?;
            }
            "--format" => {
                let v = take_value(inline, args, &mut i, "--format")?;
                if v != "text" && v != "json" {
                    return Err(format!("argument --format: invalid choice: {} (choose from text, json)", py_str_repr(&v)));
                }
                a.format = v;
            }
            _ => {
                if name.starts_with('-') && name.len() > 1 {
                    return Err(format!("unrecognized arguments: {}", args[i]));
                }
                if a.plan.is_some() {
                    return Err(format!("unrecognized arguments: {}", args[i]));
                }
                a.plan = Some(args[i].clone());
            }
        }
        i += 1;
    }
    if a.plan.is_none() {
        return Err("the following arguments are required: plan".to_string());
    }
    Ok(a)
}

/// Turn checked arguments into options; the error text matches the original.
fn options(a: &CheckArgs) -> Result<Options, String> {
    if preset(&a.preset).is_none() {
        return Err(format!("unknown preset {}; use one of {}", py_str_repr(&a.preset), PRESET_NAMES.join(", ")));
    }
    let lower = a.plate.to_lowercase();
    let parts: Vec<&str> = lower.split('x').collect();
    let sides: Vec<Option<f64>> = parts.iter().map(|p| parse_float(p)).collect();
    let (w, h) = match (sides.len(), sides.first(), sides.get(1)) {
        (2, Some(Some(w)), Some(Some(h))) => (*w, *h),
        _ => return Err(format!("--plate must look like 280x215, not {}", py_str_repr(&a.plate))),
    };
    if !((50.0..=1000.0).contains(&w) && (50.0..=1000.0).contains(&h)) {
        return Err("--plate sides must be 50 to 1000 mm".to_string());
    }
    if let Some(s) = a.scale {
        if !(2.0..=50.0).contains(&s) {
            return Err("--scale must be 2 to 50 mm per m".to_string());
        }
    }
    if !(2.0..=6.0).contains(&a.min_gap) {
        return Err("--min-gap must be 2.0 to 6.0 mm".to_string());
    }
    Ok(Options { preset: a.preset.clone(), plate: (w, h), scale: a.scale, min_gap: a.min_gap })
}

fn cmd_check(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let a = match parse_check(args) {
        Ok(a) => a,
        Err(e) => return usage_error(err, &e),
    };
    let plan = a.plan.clone().unwrap_or_default();
    let path = Path::new(&plan);
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext != "json" && ext != "svg" {
        return tool_error(err, "PLAN must be a .json or .svg file");
    }
    let opts = match options(&a) {
        Ok(o) => o,
        Err(e) => return tool_error(err, &e),
    };
    let res = match run_check(path, opts) {
        Ok(r) => r,
        Err(e) => return tool_error(err, &format!("cannot read or write: {}", e)),
    };
    let name = stem(path);
    let text = if a.format == "json" { report_json(&name, &res) } else { report_text(&name, &res) };
    let _ = write!(out, "{}", text);
    if res.errors() > 0 {
        1
    } else {
        0
    }
}

fn cmd_import_svg(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut svg_path: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut units = 100.0;
    let mut i = 0;
    while i < args.len() {
        let (name, inline) = split_opt(&args[i]);
        if name == "-o" {
            match take_value(None, args, &mut i, "-o") {
                Ok(v) => out_path = Some(v),
                Err(e) => return usage_error(err, &e),
            }
        } else if name.starts_with("-o") && !name.starts_with("--") {
            out_path = Some(name[2..].to_string());
        } else if name == "--units-per-m" {
            let v = match take_value(inline, args, &mut i, "--units-per-m") {
                Ok(v) => v,
                Err(e) => return usage_error(err, &e),
            };
            units = match float_value(&v, "--units-per-m") {
                Ok(u) => u,
                Err(e) => return usage_error(err, &e),
            };
        } else if name.starts_with('-') && name.len() > 1 {
            return usage_error(err, &format!("unrecognized arguments: {}", args[i]));
        } else if svg_path.is_none() {
            svg_path = Some(args[i].clone());
        } else {
            return usage_error(err, &format!("unrecognized arguments: {}", args[i]));
        }
        i += 1;
    }
    let (svg_path, out_path) = match (svg_path, out_path) {
        (Some(s), Some(o)) => (s, o),
        (None, _) => return usage_error(err, "the following arguments are required: svg, -o"),
        (_, None) => return usage_error(err, "the following arguments are required: -o"),
    };
    if !(units > 0.0) {
        return tool_error(err, "--units-per-m must be above 0");
    }
    let text = match fs::read(&svg_path).map_err(|e| e.to_string()).and_then(|b| String::from_utf8(b).map_err(|e| e.to_string())) {
        Ok(t) => t,
        Err(e) => return tool_error(err, &format!("cannot read or write: {}", e)),
    };
    let (data, findings) = import_svg(&text, units);
    for f in findings.iter() {
        let _ = writeln!(out, "{}", f.text());
    }
    let data = match data {
        Some(d) if !findings.iter().any(|f| f.is_error()) => d,
        _ => return 1,
    };
    if let Err(e) = fs::write(&out_path, json::to_pretty(&data, 1) + "\n") {
        return tool_error(err, &format!("cannot read or write: {}", e));
    }
    let count = |k: &str| data.get(k).and_then(|v| v.as_array()).map(|v| v.len()).unwrap_or(0);
    let _ = writeln!(out, "wrote {}: {} walls, {} routes, {} rooms", out_path, count("walls"), count("routes"), count("rooms"));
    0
}

fn usage_error(err: &mut dyn Write, msg: &str) -> i32 {
    let _ = writeln!(err, "{}\ntactmap: error: {}", USAGE, msg);
    2
}

fn tool_error(err: &mut dyn Write, msg: &str) -> i32 {
    let _ = writeln!(err, "tactmap: error: {}", msg);
    2
}

/// Run the tool with the arguments after the program name. Returns the exit code.
pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let cmd = match args.first() {
        Some(c) => c.as_str(),
        None => return usage_error(err, "the following arguments are required: cmd"),
    };
    let rest = &args[1..];
    match cmd {
        "check" => cmd_check(rest, out, err),
        "import-svg" => cmd_import_svg(rest, out, err),
        "demo" => {
            if let Some(extra) = rest.first() {
                return usage_error(err, &format!("unrecognized arguments: {}", extra));
            }
            match demo(out) {
                Ok(code) => code,
                Err(e) => tool_error(err, &format!("cannot read or write: {}", e)),
            }
        }
        "-h" | "--help" => {
            let _ = writeln!(out, "{}\n\nRaised-line tactile map checks from simple floor plans.", USAGE);
            0
        }
        "build" => usage_error(err, "the build command (STL and SVG output) is not part of this port"),
        other => usage_error(
            err,
            &format!("argument cmd: invalid choice: {} (choose from check, import-svg, demo)", py_str_repr(other)),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(args: &[&str]) -> (i32, String, String) {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        let code = run(&args, &mut out, &mut err);
        (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    fn sample(name: &str) -> String {
        samples_dir().join(name).to_string_lossy().to_string()
    }

    fn temp_file(name: &str, body: &str) -> String {
        let p = std::env::temp_dir().join(format!("tactmap-rs-{}-{}", std::process::id(), name));
        fs::write(&p, body).unwrap();
        p.to_string_lossy().to_string()
    }

    #[test]
    fn exit_0_clean_and_1_with_errors() {
        assert_eq!(call(&["check", sample("center.json").as_str()]).0, 0);
        assert_eq!(call(&["check", sample("tight.json").as_str()]).0, 1);
    }

    #[test]
    fn missing_file_exits_2() {
        let (code, _, err) = call(&["check", "no-such-file.json"]);
        assert_eq!(code, 2);
        assert!(err.contains("cannot read or write"));
    }

    #[test]
    fn empty_file_gives_tac007_and_exit_1() {
        let path = temp_file("empty.json", "");
        let (code, out, _) = call(&["check", path.as_str()]);
        assert_eq!(code, 1);
        assert!(out.contains("TAC007 error: bad JSON: Expecting value: line 1 column 1 (char 0)"));
        let path = temp_file("empty.svg", "");
        let (code, out, _) = call(&["check", path.as_str()]);
        assert_eq!(code, 1);
        assert!(out.contains("TAC007 error: SVG is not well-formed: no element found: line 1, column 0"));
    }

    #[test]
    fn bad_values_exit_2() {
        let c = sample("center.json");
        assert_eq!(call(&["check", c.as_str(), "--min-gap", "9"]).0, 2);
        assert_eq!(call(&["check", c.as_str(), "--min-gap", "abc"]).0, 2);
        assert_eq!(call(&["check", c.as_str(), "--scale", "60"]).0, 2);
        assert_eq!(call(&["check", c.as_str(), "--plate", "280by215"]).0, 2);
        assert_eq!(call(&["check", c.as_str(), "--plate", "20x215"]).0, 2);
        assert_eq!(call(&["check", c.as_str(), "--preset", "big"]).0, 2);
        assert_eq!(call(&["check", c.as_str(), "--format", "xml"]).0, 2);
        assert_eq!(call(&["check", "plan.txt"]).0, 2);
        assert_eq!(call(&["import-svg", sample("simple.svg").as_str(), "-o", "x.json", "--units-per-m", "0"]).0, 2);
    }

    #[test]
    fn wrong_option_or_command_exits_2() {
        assert_eq!(call(&["check"]).0, 2);
        assert_eq!(call(&[]).0, 2);
        assert_eq!(call(&["check", sample("center.json").as_str(), "--colour", "red"]).0, 2);
        assert_eq!(call(&["paint"]).0, 2);
        assert_eq!(call(&["demo", "extra"]).0, 2);
        let (code, _, err) = call(&["check", sample("center.json").as_str(), "--preset", "big"]);
        assert_eq!(code, 2);
        assert!(err.contains("unknown preset 'big'; use one of ada-2010, ukaaf-b008, nls-800"));
    }

    #[test]
    fn json_report_key_order() {
        let (code, out, _) = call(&["check", sample("center.json").as_str(), "--format=json"]);
        assert_eq!(code, 0);
        let v = json::parse(&out).unwrap();
        let keys: Vec<String> = match &v {
            Value::Object(items) => items.iter().map(|(k, _)| k.clone()).collect(),
            _ => Vec::new(),
        };
        assert_eq!(keys, vec!["plan", "scale", "plate", "errors", "warnings", "key", "findings"]);
    }

    #[test]
    fn import_svg_round_trip() {
        let out_path = std::env::temp_dir().join(format!("tactmap-rs-{}-plan.json", std::process::id()));
        let out_text = out_path.to_string_lossy().to_string();
        let (code, out, _) = call(&["import-svg", sample("simple.svg").as_str(), "-o", out_text.as_str()]);
        assert_eq!(code, 0);
        assert!(out.ends_with("3 walls, 1 routes, 2 rooms\n"));
        assert_eq!(call(&["check", out_text.as_str()]).0, 0);
        let (code, _, _) = call(&["import-svg", sample("transform.svg").as_str(), "-o", out_text.as_str()]);
        assert_eq!(code, 1);
    }

    #[test]
    fn demo_exits_0_with_summary() {
        let (code, out, _) = call(&["demo"]);
        assert_eq!(code, 0);
        assert!(out.contains("center: scale 10.0 mm/m, plate 280 x 215 mm, 5 walls, 1 route, 5 symbols, \
                              5 labels (1 in key), 0 errors, 1 warning\n"));
        assert!(out.ends_with("8 samples, 2 built, 6 with errors\n"));
        for i in 1..10 {
            assert!(out.contains(&format!("TAC00{}", i)), "TAC00{} missing", i);
        }
    }
}
