# tactile-map-generator-rs

[![ci](https://github.com/andrew-myers-collab/tactile-map-generator-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/andrew-myers-collab/tactile-map-generator-rs/actions/workflows/ci.yml)

A Rust port of `tactile-map-generator` (Python). It has the same rules, rule IDs, messages, rounding, and
exit codes, and it gives the same reports on the same synthetic plans. No crates: the standard library only.

## Problem
People who are blind or have low vision can learn a building layout from a raised-line map, but such
maps are slow to make by hand and easy to clutter. `tactmap` reads a simple floor plan (JSON or a small
SVG subset), sets the map scale, checks spacing and clutter rules, places braille room labels, and moves
labels that do not fit to a braille key. This port gives the checks and the reports; it does not write
the STL or SVG files of the original (see "Differences from the original").

## Quick start
```
cargo run --quiet -- demo                                        # check every sample plan
cargo run --quiet -- check samples/center.json                   # text report
cargo run --quiet -- check samples/center.json --format json     # JSON report
cargo run --quiet -- import-svg samples/simple.svg -o plan.json  # SVG subset to a JSON plan
cargo test                                                       # unit and golden tests
```
Options for `check`: `--preset ada-2010|ukaaf-b008|nls-800`, `--plate 280x215`, `--scale S` (mm per m,
2 to 50), `--min-gap G` (2.0 to 6.0 mm), `--format text|json`. `import-svg` takes `--units-per-m`
(default 100). Exit codes: 0 no errors (warnings allowed), 1 one or more TAC errors, 2 usage error or
unreadable file.

## Sample output
Output of the original on the sample plans, saved in `golden/` (the port must give the same text):
```
$ tactmap check samples/center.json
center: scale 10.0 mm/m, plate 280 x 215 mm, 5 walls, 1 route, 5 symbols, 5 labels (1 in key), 0 errors, 1 warning
TAC004 warning: label 'Storage Closet' replaced by 'sc' (see key) near (180.0, 130.0) mm on the map
Key:
  sc = Storage Closet

$ tactmap check samples/tight.json
tight: scale 10.0 mm/m, plate 280 x 215 mm, 4 walls, 0 routes, 0 symbols, 0 labels (0 in key), 1 error, 1 warning
TAC003 warning: wall segment 2.0 mm long (min 3.0) near (60.0, 51.0) mm on the map
TAC002 error: lines 1.5 mm apart (need 3.0) near (30.0, 30.8) mm on the map
```
The last line of `demo`: `8 samples, 2 built, 6 with errors`.

## Plan format
Plan units are meters; map units are millimeters.
```json
{"title": "Demo Center", "scale": 10,
 "walls": [[[0,0],[20,0],[20,14],[0,14],[0,0]], [[8,0],[8,6]], [[8,8.5],[8,14]]],
 "routes": [[[2,1],[2,7],[14,7]]],
 "rooms": [{"label": "Lobby", "at": [4, 10], "abbr": "lb"}],
 "symbols": [{"type": "entrance", "at": [3.2, 0.8]}]}
```
- `scale` (mm per m, 2 to 50) is optional. Without it the tool fits the plan to the plate:
  `s = min((W - 2m) / dx, (H - 2m - title_h) / dy)`, rounded down to 0.5.
- `walls` and `routes` are polylines of 2 or more points. A gap in a wall is a doorway.
- `rooms`: `label`, anchor `at`, optional `abbr` (1 to 3 characters) for the key.
- `symbols`: `you_are_here`, `entrance`, `stairs`, `elevator`, `restroom`.

SVG subset for `import-svg` and for `.svg` plans: `line`, `polyline`, `polygon`, `rect`, and `text`. A shape
with `class="route"` or a `stroke-dasharray` attribute is a route; other shapes are walls. `text` is a
room (`data-abbr` gives the abbreviation); the first `<title>` is the map title. The SVG Y axis is flipped.

## Rules
| ID | Severity | Fires when |
|---|---|---|
| TAC001 | error | With a given scale, the drawing plus margins and title exceeds the plate. |
| TAC002 | error | Two segments that do not touch are closer than min_gap on the map. Adjacent segments of one polyline are skipped. |
| TAC003 | warning | A wall or route segment is shorter than min_feature (3.0 mm) on the map. |
| TAC004 | warning | A room label was replaced by its abbreviation (key entry made). |
| TAC005 | error | A room label and its abbreviation both fail to fit, or abbr is missing when needed. |
| TAC006 | error | A symbol is closer than min_gap to a wall or route segment, or to another symbol. |
| TAC007 | error | Input error: bad JSON shape, polyline with fewer than 2 points, unknown symbol type, empty label, unsupported character, SVG `transform`. |
| TAC008 | warning | SVG element that is not supported (skipped and named). |
| TAC009 | warning | More than 12 room labels or more than 10 symbols. |

A segment distance at or below 0.01 mm means the segments touch and is not flagged. Label placement tries
the box centered on the anchor, then 8 offsets (N, S, E, W, NE, NW, SE, SW), then the abbreviation.

Braille: uncontracted (grade 1) Unified English Braille with capital, capitals-word, numeric, and grade 1
indicators. Dot presets: ada-2010 (midpoints of 2010 ADA Standards Table 703.3.1), ukaaf-b008 (UKAAF B008,
April 2017), nls-800 (NLS Specification 800, 2008, section 3.2). Indicator rules follow ICEB, The Rules of
Unified English Braille, Third Edition, 2024. General design guidance comes from BANA, Guidelines and
Standards for Tactile Graphics, 2022 edition. The numeric defaults are this project's choices, not values
quoted from BANA.

## Statement
A tactile reader should test every map before it is used. This tool checks spacing rules chosen by
this project; it does not check conformance with any guideline.

## Design notes
- `src/json.rs`: a small JSON reader (with the error text of the Python reader) and a writer that gives
  the same layout and number format as Python `json.dumps`. Also `repr()` and `format(x, "g")` helpers.
- `src/svg.rs`: a small XML reader (elements, attributes, text, entities, comments, CDATA) and the SVG
  subset import. Elements are visited in document order, as `ElementTree.iter()` does.
- `src/plan.rs`: findings and plan validation (TAC007).
- `src/geometry.rs`: segment distance with clamped parameters, box tests, transform, fit scale.
- `src/rules.rs`: layout, TAC001-TAC006, TAC009, and label placement. The checks return new findings
  instead of changing shared state; the layout owns the plan while the result is built.
- `src/cli.rs`: argument parsing, the text and JSON reports, and the demo. `src/main.rs` only calls it.
- `tests/golden.rs`: runs the binary on each golden case and compares the output with the original.

## Differences from the original
- Not ported: the `build` command and all file output that it makes: binary STL meshes (`map.stl`,
  `key.stl`), the SVG preview (`preview.svg`), and `report.txt`. The port gives `build` a usage error (exit 2).
- Not ported: the mesh module (plate, wall bars, joint prisms, route dashes, symbols, dot caps), the
  watertight mesh check, and the OpenSCAD view file. These are 3D-model and image outputs, out of scope.
- `demo` prints the same lines as the original demo, but writes no `demo-out/` files. "built" counts
  the plans that the original would build.
- Usage error text (stderr) is shorter than the text of Python `argparse`. Option name prefixes
  (for example `--form` for `--format`) are not accepted. Exit codes are the same.
- Error text of a bad JSON file follows the Python reader for the common cases; for rare cases the text
  after "bad JSON:" can differ. The text after "SVG is not well-formed:" follows the expat messages for
  common cases only, and columns count characters, not bytes.
- A file that is not UTF-8 gives exit code 2 (the original stops with a Python traceback).
- `format(x, "g")` and `repr()` are written by hand; they match Python for the values these reports use.

## Limits
- No curves (`path`, arcs, Beziers), images, DXF, multiple floors, textures, area fills, or audio.
- No contracted (grade 2) braille. Labels are one braille line.
- Spacing is measured between line centers, not between line edges.
- Symbols must sit at least min_gap from routes too.
- The code was written without a local Rust compiler; GitHub Actions builds and tests it.

## Data
All data is synthetic. Sample plans are invented and do not show any real building.

## License
MIT, see `LICENSE`.
