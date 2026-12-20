# BLF generic constraints experiment

All six BLF runs used seed `1`, a 10,000 ms limit, and `--profile generic`. Every benchmark row ended `ok`; every saved layout reports `validation_status=valid`, and all six saved files passed the CLI validator.

| File | Unconstrained sets | Locked angles (0°/180°) | With defect | Validator |
|---|---:|---:|---:|---|
| `examples/input.json` (`20 × 10`) | 5 | 4 | 4 | valid (3/3 scenarios) |
| `examples/contest_input.json` (`6000 × 1500`) | 357 | 345 | 358 | valid (3/3 scenarios) |

Defect rectangles used (`x, y, w, h`, in mm): `examples/input.json`: `(15, 6, 3, 3)`; `examples/contest_input.json`: `(3000, 500, 200, 200)`. Both are within their sheet boundaries.

The bench's `--save-layouts` files use the flat official JSON format (`placements`), so standalone validation was run with `--format official`. The default internal-format command rejects these files as `invalid_json`; the bench itself validates each candidate internally before saving it, including allowed-angle checks.

Inputs, CSVs, and saved solutions are under `results/nd1_exp/`; the plotted defect layout is `docs/defect_layout.png`.
