# CODEX TASK — Audit & Update GL-Tech Rust Benchmark to IT Hackathon 2026 Official Specification

> **Repository:** `https://github.com/luongisme/HKT-Benchmark-perfomance`
> **Baseline audited:** `main` at commit `ea4c4c81a5c3d4186157229b3a070feec905a2e6` (2026-12-13 08:34:54 UTC).
> **Primary source:** file `02 - Đề thi IT Hackathon 2026(2).docx` supplied by the user (official contest statement, dated 2026-12-02). Its relevant requirements are fully transcribed below so this prompt is self-contained; do not assume Codex can access the chat attachment unless the user has separately copied it into the workspace.
> **Task type:** implement compliance corrections to infrastructure. **Do not implement Sparrow, HPFN, MaxRects or other nesting solvers in this task.**

## 0. Role, source precedence, working rules

Act as a careful Rust engineer and independent benchmark reviewer. Inspect the actual checked-out repository before edits; do not assume the source is unchanged since the audited commit. Produce **a correct official-input / official-output / validator / evaluator / benchmark foundation**, while preserving the existing generic toy examples and useful public APIs where practical.

Source precedence for behavior: (1) authoritative publicly available checker behavior, **if actually reproduced and verified**; (2) official contest statement copied below; (3) user-provided direct BTC clarification, identified as such; (4) internal design choices. Never present (3) or (4) as if the official document explicitly guaranteed it. When official text is inconsistent, document the conflict and implement a strict submission gate; do not silently choose an optimistic scoring interpretation.

Before editing: inspect `README.md`, `AGENTS.md`, `src/{main,input,model,geometry,validate,evaluate,bench,solver}.rs`, and `tests/*.rs`. Check `git status` and preserve user changes. Make the smallest coherent set of changes, add tests, update documentation, and execute quality checks. Do not change official numbers merely to make a test pass. Do not hardcode any per-file optimal solutions or identify test inputs by filename/hash; do not use network in solver execution.

## 1. Verified contest contract — MUST be preserved

| Concept | Required behavior | Status in current code |
|---|---|---|
| Fabric dimensions | **L = 6000 mm, W = 1500 mm**, so sheet area **9,000,000 mm²** | `input.rs` currently accepts arbitrary positive real L/W. Keep that for generic tests, add strict **contest profile**. |
| Piece shapes | Simple polygons **and circles** | `Shape` currently only supports polygons. |
| Maximum types | **30** types per set | Not enforced. |
| Maximum pieces | **40** total pieces per set, `sum(quantity)` | Not enforced. |
| Polygon vertices | **3–256** listed vertices (can be concave and have collinear edges; no holes and no self-intersections) | Minimum enforced; maximum absent. |
| Circle input | `radius` **integer >= 1**, instead of `vertices` | Unsupported. |
| Polygon input | `id`, positive integer `quantity`, ordered CCW `vertices: [[x,y],...]`; input vertex values documented with **up to 6 fractional decimal digits** | Mostly parsed. Check strict schema and edge cases. |
| Motion | Rotate freely 0° <= θ < 360°, **no reflection or scaling**, translate freely | Internal `rotation_deg` modulo 360 is fine: the final transform is equivalent. Do not reject a valid final layout merely because an *internal* angle was represented as -90° or 450°. |
| Coordinates | `x` along L to the right; `y` along W upwards; (0,0) lower-left | Currently correct. |
| Sheet boundary | Entire piece within `[0,L] × [0,W]`, boundary contact allowed | Currently checked for polygon only. |
| Minimum distance | Euclidean distance between every pair of pieces **g = 1 mm**, including same/different sets; no mandatory gap from the fabric boundary | Currently hard-coded 1 mm for polygons. |
| Official numeric tolerance | **ε = 0.000001 mm (1e-6)** for boundary, `distance >= 1 - ε`, and maximum residual of each submitted polygon vertex from its best rigid fit | `geometry.rs` currently uses `1e-9` — **incorrect**. |
| Polygon rigid-fit validation | Checker fits one proper 2-D rotation + translation using all submitted vertices and checks residual <= ε; subsequent boundary and clearance checks use the *fitted* rigid polygon | No official JSON rigid-fit validation yet: internal representation is accepted directly. |
| Circle output | `center: [cx,cy]`, not vertices; geometry must use the exact circle | Unsupported. |
| Polygon output | Final `vertices` in **same count and order as input**; no `rotation_deg` required in submitted JSON | Current `Solution` uses internal `sets` / `rotation_deg` / `translation_mm` and is **not** contest schema. |
| Complete sets | Every `set_id` must contain exactly each type's `quantity`; **no incomplete set submitted** | Current internal strict checker checks per-set quantity. |
| Empty solution | `{"placements":[]}` is valid, n=0, WA=9,000,000 | Current internal `{"sets":[]}` valid; contest empty schema missing. |
| One-set area | `A_set = Σ quantity_i × area(shape_i)` with polygon shoelace area and **circle area πr²** | Polygon only. |
| Official objective | `WA = L × W - Nf × A_set`, minimize WA / maximize valid completed sets for a fixed input | Formula currently correct for all-valid polygons. |
| Official utilization | `Nf × A_set / (L × W)`, a **ratio 0..1** | Code reports `utilization_pct` 0..100; maintain a separate percentage field only if clearly labeled. |
| WA tie | **Difference < 0.01 mm²** regarded as tied; official final comparison considers **total WA** | No explicit comparator/aggregate. Never round individual WA before summing. |
| Time limit | **120 seconds per test** in contest; per clarification previously received from BTC, time on team's web is measured from submitting input to receiving output | CLI currently accepts arbitrary time and default example is 10 s; server/worker `solve_ms` isn't web end-to-end. |
| Official invalid/timeout treatment | Official scoring section says an invalid or over-time test is scored at WA=L×W | Current benchmark labels invalid, but does not simulate this scoreboard penalty. |

**Official DOCX locations:** p.1 problem/motion/gap/WA; p.2 coordinate system, rigid fit, circle, epsilon and per-set validity; p.3 limits and JSON schema; p.4 output examples; p.5 train-vs-general distinction, constraints on rendering, scoring.

**CRITICAL:** The official statement *does* mention circles multiple times (p.1, p.2, p.3, p.4, p.5). Training data being polygon-only is **not** proof circles are excluded. The 1000 published training JSONs contain only polygons; optimize polygon solver later if desired, but parser, checker, metrics, and official output must support circles now.

### Ambiguities and contradictions — DO NOT silently resolve

1. Page 2 says final n is obtained after subtracting invalid sets. Page 5 warning about bitmap states that a single clearance violation may result in `n=0`. Page 5 scoring also says an invalid test scores WA=L×W. The user's separate BTC Q&A indicates `Nf = N - Ne`, but the exact published checker behavior for **cross-set collisions and malformed output** still needs differential testing. Therefore:
   - `strict_validate` / export gate: any invalid placement or incomplete set means **do not export as a valid submission**. Always keep a verified valid incumbent.
   - `contest_score` / checker-compat mode: **do not claim official equivalence** until validated against released checker. Report both conservative whole-test-invalid penalty and per-set diagnostic counts when applicable, keeping the two modes clearly distinct.
   - For a collision involving set A and set B, do **not** assume only A or only B is invalid; this must be checked against checker, or conservatively treat both as implicated in diagnostics.
2. The official text discusses time as a tie-break; BTC's supplementary explanation suggests overall ranking may involve more criteria. Report timing separately and avoid hardcoding an unsupported final competition ranking algorithm.
3. `set_id` is an integer used for grouping. An **exporter** should canonically number sets 1..N; a parser/validator should not invent a stricter *checker* requirement (e.g. consecutive IDs) without evidence.
4. The statement says there are 6–16 types and 4–96 vertices **in train** but has broader general limits. Do not use train-specific ranges as contest hard limits.

## 2. Required code changes, in order

### P0 — Single source of truth for contest rules

- Create one explicit, documented contest rules module/config (`src/contest_rules.rs` or equivalent), with named constants for dimensions, gap, epsilon, max types, max pieces per set, polygon vertex limits, max wall time, and WA tie tolerance. No duplicated magic literals across parser/validator/scorer/tests.
- Separate `contest` and `generic` input profiles so existing `examples/input.json` (20 × 10 mm) and tests remain usable. Contest profile requires L/W exactly 6000/1500; generic profile stays useful for geometry unit tests.
- Ensure a valid training file can be processed with `contest` profile, and examples can be processed with `generic` profile. State CLI defaults unambiguously. Avoid silent normalization that changes original vertex count/order.

### P0 — Input parsing and shape model (`src/input.rs`, `src/model.rs`)

- Extend `Shape` to include polygon and circle, with a radius stored as a real value for computation but **validate input is an integer >= 1** in contest mode.
- Disallow both/neither `vertices` and `radius` for the same type, unknown fields under strict contest parsing, duplicate/blank IDs, zero quantity, non-finite or malformed numerical values.
- Enforce: max 30 piece types, `Σ quantity <= 40`, polygon vertex count 3..256 in contest profile, and exact L/W. Preserve input vertex order and coordinates for serialization.
- Keep polygon local coordinate representation and closed-loop handling correct. The list submitted must have **exactly the same original number of vertices**, including any explicit closure vertex if accepted as input; do not accidentally output a simplified or deduplicated polygon. Since the official data promises no adjacent duplicates, document handling of out-of-contract inputs rather than silently rewriting them.
- Use `area(circle) = π*r*r` and a finite area check. Provide accessors as needed without disrupting `Solver` trait unnecessarily.

### P0 — Official output I/O (`src/contest_io.rs`, CLI)

Official output is **one top-level object**:

```json
{
  "placements": [
    {"set_id": 1, "piece_id": "R1", "vertices": [[0,0],[60,0],[60,80],[0,80]]},
    {"set_id": 1, "piece_id": "R1", "vertices": [[180,0],[180,60],[100,60],[100,0]]},
    {"set_id": 1, "piece_id": "C1", "center": [260,50]}
  ]
}
```

- Retain internal `Solution { sets: [...] }` and `Placement {piece_id, rotation_deg, translation_mm}` if useful, but **never present it as the contest submission format**.
- Implement `internal_solution -> official JSON` and `official JSON -> parsed official placements` (for independent checker/testing). Each polygon's output points are **world-space vertices generated from the original input shape**; each circle output is its true center. No angle, scale, or SVG in official output.
- Existing internal anchor rule is valid: for original first vertex `P0`, internal local vertex `(Pi-P0)` and translation `T_anchor`, output `Qi = T_anchor + R(θ)(Pi-P0)`; equivalent to checker formula `T + R(θ)Pi`.
- Serialize finite `f64` faithfully (enough digits for at least 9 fractional decimal places where relevant; prefer lossless round-trip serialization). Do not round vertices to 3–6 decimals or reuse simplified search geometry to emit final output.
- Round-trip **the actual serialized output** through the official parser and validator before final submission. Introduce explicit CLI subcommand(s) if needed; document exact syntax rather than leaving the feature inaccessible.

### P0 — Geometry/validation (`src/geometry.rs`, `src/validate.rs`)

- Replace contest checker tolerance `1e-9` with `1e-6` *in contest mode*. Keep precision concerns separate from a solver safety margin. Exact acceptance boundary: **`distance >= 1.0 - 1e-6`** and boundary tolerance ±1e-6. A solver may choose a larger gap (e.g. 1.01) for robustness, but this must **never alter the scoring checker threshold**.
- Validate a submitted polygon using a fitted **proper rotation + translation** (not a reflection), same number/order of original vertices, max residual 1e-6, and then validate containment/gap **using the fitted shape**. For internal layout validation, validate geometric transformations with the same final geometry semantics. Do not confuse the polygon centroid (area centroid) with the **mean of submitted vertices** used for fitting.
- Add circle-circle, circle-polygon, polygon-circle collision and Euclidean clearance checks. Use real circles in final validator, not polygonal approximations. Circle boundary check uses `cx±r`, `cy±r`. Circle extent contributes to used length.
- Preserve correct polygon-polygon handling for concavities, nested polygons, touching edges, crossing edges, zero-length edges and collinear input vertices. Respect pairwise gap **across all sets**.
- Consider a spatial broad phase (AABB with clearance inflation, grid/R-tree) because valid outputs can contain hundreds or >1000 pieces. Broad phase must be conservative: it may do extra narrow checks, **never miss a collision**. Keep correctness tests before optimization.
- Errors need stable codes and identification of the placement and any other placement/set involved.

### P0 — Evaluation (`src/evaluate.rs`)

- Compute `A_set`, `Nf`, `WA`, `utilization_ratio = occupied_area/sheet_area` (0..1), and optionally explicitly named `utilization_pct = ratio * 100` for existing consumers.
- A true strict-valid result is scored by the official formula. Do not score an invalid submission as a successful complete layout. Add explicit conservative invalid/timeout scoreboard WA=`L*W` when needed, and label it as scoring policy, distinct from strict validation and unverified per-set checker behavior.
- Keep `used_length_mm` and `end_remnant_area_mm2` as **secondary metrics**; they must never change official WA ordering.
- Aggregate **total** WA across inputs at `f64` precision. Compare totals as tied only if absolute difference `< 0.01 mm²`; do not `round(wa, 2)` per file before summing. Include validity/timeout rates and full status in summaries. Consider guarding erroneous negative WA from invalid overcounts.

### P1 — Benchmark runner (`src/bench.rs`, `src/solver.rs`, CLI)

- Registry is presently empty (`registry()` returns `Registry::default()`); `bench --solver all` cannot succeed until at least one solver is registered. **Do not fake a solver** or add nesting algorithms as part of this change. Tests may inject fixture solvers as before.
- Keep: `parse_ms`, `solve_ms` (including adapter initialization), `validate_ms`, `serialize_ms`, and `wall_time_ms`. Explain exactly which time includes what. Current `runtime_ms = parse + solve + validate` is **not** browser upload-to-download latency.
- Current batch parses once per file, then repeats the same `read_normalize_ms` in every solver's row. That is useful for a shared-input microbenchmark, **not** a fully independent end-to-end run. Name and distinguish the modes; do not make false comparisons to official web timing.
- For the actual contest web, separately instrument `client_submit_to_download_ms` and server request wall time. Solver's deadline must leave configurable safety overhead for parsing, validation, serialization and network. Do not claim CLI local times are official times.
- `catch_unwind` **does not stop hanging code**; hard timeout needs process isolation and termination (or document as a deferred implementation with tests/fallback). Preserve a last valid incumbent across later solver attempts so a timeout doesn't throw away all progress. If implementing worker isolation is too large for this patch, make the limitation visible and actionable in README; never label it "hard timeout" prematurely.
- Prevent CSV overwrites as currently designed; include solver ID, seed, file, config, build/commit metadata as available. Distinguish failures: `input_error`, `solver_error`, `invalid_layout`, `timeout`, `evaluation_error`, `ok`.

### P1 — Clean repository and documentation

- `.gitignore` currently has `/target/` and `/data/`, but previously committed `target/` artifacts are **still tracked**, as are `src/main.exe` and `src/main.pdb`. Remove only from Git index (`git rm --cached`), not the user's local files; add ignores for relevant Windows artifacts. Do not commit training dataset or generated output.
- Update README with official contract, difference between training and general cases, `contest` vs `generic` mode, official output examples, time measurement semantics, known checker ambiguity, and exact CLI commands. Update `AGENTS.md` if workflow changes.
- Do not break Rust stable Windows MSVC. Keep existing dependencies unless new crates are justified.

## 3. Required testing & acceptance criteria

Add tests (and adapt existing tests) that cover at minimum:

1. **Official mixed input:** rectangle `R1` twice, circle `C1` radius 50. Input area per set is `2*(60*80) + π*(50^2) = 17453.981633974483 mm²` (f64 tolerance appropriate). Official n=1 example from the document is valid. Expected `WA≈8982546.018366026 mm²`, `utilization_ratio≈0.0019393312926638314`.
2. **Official empty output:** `{"placements":[]}`, valid, Nf=0, WA=9,000,000, utilization=0.
3. **Contest bounds/limits:** reject wrong L/W, >30 types, `sum(quantity)>40`, polygon with <3 or >256 vertices, missing shape, both shapes, invalid circle radius (0, negative, fractional), zero quantity, duplicate ID.
4. **Clearance boundaries:** gap exactly 1 mm accepted; `1-0.5e-6` accepted under checker epsilon; `1-2e-6` rejected; include diagonal and near-corner distances, touching/intersecting pieces, polygon containment, polygon inside concavity with sufficient gap.
5. **Circle geometry:** two circles; circle vs polygon; circle fully inside polygon; polygon inside circle; circle near fabric edge; circle with x+r beyond sheet by >epsilon.
6. **Rigid transforms:** 0°, 90°, arbitrary angle, negative/internal wrapped angle, preserving original vertex order; reject reflection, scale, wrong number/order of vertices, perturbation >1e-6; verify tolerance and check on rigid fitted shape, not raw output vertices.
7. **Set counts:** unknown `piece_id`, missing/extra quantity, repeated set IDs correctly group pieces, cross-set clearance, empty solution. Test errors identify affected IDs.
8. **Serialization:** official JSON parses again, original vertex count/order preserved, no internal-only fields, no non-finite JSON, real-circle center emitted, stress-test precision at coordinates near x=6000.
9. **Evaluator:** utilization ratio 0..1 (not percent); circle area included; aggregate WA and `<0.01` tie threshold with edge cases.
10. **Benchmark:** duplicate input/solver policies, invalid input, fake solver panic/failure/timeout, process hard timeout if implemented, no fake success when registry empty, separate wall time and stage times, repeated run metadata, release build.
11. **Dataset smoke test:** load `train/set_000000.json`, `set_000001.json`, `set_000002.json` from the official dataset (external path, do not commit training data). If full dataset is present, run contest-profile normalization on all 1000 input files. Check that all pass; record evidence rather than assuming success.
12. **Differential testing with published BTC checker:** if checker code/API is actually accessible, compare decisions and metrics on the official examples and edge-case fixtures; document disagreements. If not accessible, add a clearly marked pending oracle test specification. **Never claim parity without running it.**

Existing `examples/input.json` and `examples/solution.json` are toy geometry fixtures (20×10 mm). Keep their tests running under generic mode, not contest mode. Existing test expectations `utilization_pct = 5.5` may remain if the compatibility percentage field is kept; add official ratio expectations separately.

## 4. Desired CLI/API behavior

Keep or gently migrate existing commands (`normalize`, `validate`, `evaluate`, `list-solvers`, `bench`). Make official schema and profile explicit. The following commands illustrate intended UX; choose precise options and document actual implemented syntax:

```powershell
# Generic fixture (must remain usable)
cargo run --release -- normalize examples/input.json --profile generic

# Validate real contest input
cargo run --release -- normalize "D:\GLTechBench\ITHackathon\train\set_000000.json" --profile contest

# Score a real official-format solution with original contest input
cargo run --release -- evaluate --profile contest --input input.json --solution official_output.json --format official

# No solver is registered yet, so this is a future command and must currently report a clear error
cargo run --release -- bench --input "D:\GLTechBench\ITHackathon\train" --solver all --seed 42 --time-limit-ms 120000 --output results\run01.csv
```

The CLI must not silently interpret official `{"placements":[]}` as internal `{"sets":[]}`, nor interpret official `vertices` as internal `translation_mm`.

## 5. Implementation checkpoints / what Codex must return

Proceed in this order, without asking unnecessary questions:

- **Checkpoint A:** summary of exact defects and plan; confirm target commit and working tree; identify whether any new changes have appeared since the audited snapshot.
- **Checkpoint B:** implement contest rules/profile, input/circle model, official I/O, strict validator, evaluator, and tests. This is the **non-negotiable core**.
- **Checkpoint C:** improve benchmark observability, worker/deadline handling as feasible, CSV metadata, and docs; keep any unimplemented hard-timeout features explicitly marked as pending.
- **Checkpoint D:** ensure `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo build --release` pass (report any environment limitations honestly). Report test counts and files changed.
- **Checkpoint E:** give exact copy-paste PowerShell commands for users to read their external BTC train directory, validate official sample outputs, and later benchmark registered solvers. Include any remaining source ambiguities, especially invalid-set handling and independent checker parity.

**Definition of done:** Real contest input is accepted (including circles), internal solutions can be transformed into exact official output, output is independently revalidated with checker-level tolerances and rigid-fit semantics, formula/ratio/WA behavior matches the documented contract, toy fixtures still work, tests are comprehensive, and benchmark time labels cannot be mistaken for official end-to-end timing.

**Scope fence:** Do not redesign the optimization algorithms, add premature ML/AI, assume all contest data is polygon-only, or alter judging tolerances to make baseline layouts appear better. If work needs staging, finish the P0 correctness core first and clearly report which P1 items remain open.
