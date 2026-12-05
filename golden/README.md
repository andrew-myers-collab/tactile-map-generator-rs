# Golden files

Each case was made by running the original Python tool (`tactile-map-generator`, `python -m tactmap`)
on this machine with the inputs in `golden/inputs/`. No value was written by hand.

- `cases.txt`: one line per case, `name|arguments`.
- `<name>.out`: standard output of the original (line ends normalized to LF).
- `<name>.code`: exit code of the original.
- `<name>.plan.json`: the plan file that `import-svg` wrote (import cases only).
- `demo.out` / `demo.code`: output of `python -m tactmap demo` (the sample plans in `samples/`).

Inputs: the eight sample plans of the original, plus three synthetic plans made for this port:
`messy.json` (many TAC007 input errors), `fit.json` (no scale given, so the fit scale is used), and
`nested.svg` (XML declaration, comment, entity, nested group, `<path>` and `<tspan>`).

Cases cover a clean plan (`center`, `simple`, `fit`), planted defects (`tight`, `crowded`, `symbol_clash`,
`bad`, `too_big`, `transform`, `messy`), and edge cases (other presets, plate and scale options, a
`--min-gap` change, `--opt=value` form, SVG import with `--units-per-m`).
