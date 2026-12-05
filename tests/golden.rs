//! Golden tests: the port output must equal the output of the original on the same input.
//! Text reports are compared line by line; JSON reports are compared value by value
//! (numbers equal within 1e-9, keys in the same order).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tactmap::json::{parse, Value};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read_text(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {}", path.display(), e));
    text.replace("\r\n", "\n")
}

/// Same JSON value: numbers within 1e-9, objects with the same keys in the same order.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| p.0 == q.0 && same(&p.1, &q.1))
        }
        _ => match (a.as_f64(), b.as_f64()) {
            (Some(x), Some(y)) => (x - y).abs() <= 1e-9,
            _ => a == b,
        },
    }
}

fn args_of(name: &str) -> Vec<String> {
    let cases = read_text(&root().join("golden").join("cases.txt"));
    for line in cases.lines() {
        let parts: Vec<&str> = line.splitn(2, '|').collect();
        if parts.len() == 2 && parts[0] == name {
            return parts[1].split_whitespace().map(|s| s.to_string()).collect();
        }
    }
    panic!("no golden case {}", name);
}

fn check_case(name: &str) {
    let args = if name == "demo" { vec!["demo".to_string()] } else { args_of(name) };
    fs::create_dir_all(root().join("target")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tactmap"))
        .args(&args)
        .current_dir(root())
        .output()
        .expect("run tactmap");
    let got = String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n");
    let golden = root().join("golden");
    let want = read_text(&golden.join(format!("{}.out", name)));
    let want_code: i32 = read_text(&golden.join(format!("{}.code", name))).trim().parse().unwrap();
    assert_eq!(output.status.code(), Some(want_code), "exit code of case {}", name);
    let is_json = args.iter().any(|a| a == "json" || a == "--format=json");
    if is_json {
        let g = parse(&got).unwrap_or_else(|e| panic!("case {}: port output is not JSON: {}", name, e));
        let w = parse(&want).unwrap();
        assert!(same(&g, &w), "case {}: JSON differs\n--- port\n{}\n--- golden\n{}", name, got, want);
    } else {
        assert_eq!(got, want, "case {}: text differs", name);
    }
    // import-svg cases also compare the written plan file.
    let plan_golden = golden.join(format!("{}.plan.json", name));
    if plan_golden.exists() {
        let i = args.iter().position(|a| a == "-o").unwrap();
        let written = read_text(&root().join(&args[i + 1]));
        let g = parse(&written).unwrap();
        let w = parse(&read_text(&plan_golden)).unwrap();
        assert!(same(&g, &w), "case {}: plan file differs", name);
    }
}

#[test]
fn golden_center_json() {
    check_case("center_json");
}

#[test]
fn golden_center_text() {
    check_case("center_text");
}

#[test]
fn golden_tight_json() {
    check_case("tight_json");
}

#[test]
fn golden_tight_text() {
    check_case("tight_text");
}

#[test]
fn golden_bad_json() {
    check_case("bad_json");
}

#[test]
fn golden_bad_text() {
    check_case("bad_text");
}

#[test]
fn golden_too_big_json() {
    check_case("too_big_json");
}

#[test]
fn golden_too_big_text() {
    check_case("too_big_text");
}

#[test]
fn golden_crowded_json() {
    check_case("crowded_json");
}

#[test]
fn golden_crowded_text() {
    check_case("crowded_text");
}

#[test]
fn golden_symbol_clash_json() {
    check_case("symbol_clash_json");
}

#[test]
fn golden_simple_svg_json() {
    check_case("simple_svg_json");
}

#[test]
fn golden_simple_svg_text() {
    check_case("simple_svg_text");
}

#[test]
fn golden_transform_svg_json() {
    check_case("transform_svg_json");
}

#[test]
fn golden_transform_svg_text() {
    check_case("transform_svg_text");
}

#[test]
fn golden_messy_json() {
    check_case("messy_json");
}

#[test]
fn golden_messy_text() {
    check_case("messy_text");
}

#[test]
fn golden_fit_json() {
    check_case("fit_json");
}

#[test]
fn golden_fit_text() {
    check_case("fit_text");
}

#[test]
fn golden_nested_svg_text() {
    check_case("nested_svg_text");
}

#[test]
fn golden_center_nls_small() {
    check_case("center_nls_small");
}

#[test]
fn golden_center_ukaaf_scale() {
    check_case("center_ukaaf_scale");
}

#[test]
fn golden_crowded_gap2() {
    check_case("crowded_gap2");
}

#[test]
fn golden_fit_scale5() {
    check_case("fit_scale5");
}

#[test]
fn golden_import_simple() {
    check_case("import_simple");
}

#[test]
fn golden_import_nested() {
    check_case("import_nested");
}

#[test]
fn golden_import_transform() {
    check_case("import_transform");
}

#[test]
fn golden_demo() {
    check_case("demo");
}
