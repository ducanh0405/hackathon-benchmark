# Generic BLF constraints: design note

## Input and model

Generic instance JSON accepts two optional top-level fields:

```json
{
  "allowed_angles": [0.0, 180.0],
  "defects": [{ "x": 15.0, "y": 6.0, "w": 3.0, "h": 3.0 }]
}
```

`RawInstance` deserializes these as `Option<Vec<f64>>` and `Option<Vec<DefectRect>>` (`src/layout/input.rs:66-79`). Parsing rejects non-finite angles and defect rectangles with non-finite coordinates, non-positive dimensions, or extents beyond the sheet (`src/layout/input.rs:266-300`). They are stored on `Instance` and exposed through read-only accessors; a defect has `x`, `y`, `w`, and `h` fields (`src/layout/model.rs:11-67`). Omitted fields mean no added constraint.

## Validation and BLF

The generic validator enforces each internal placement's `rotation_deg` against `allowed_angles`, allowing equivalent angles modulo 360° with a `1e-8` tolerance (`src/validation/validate.rs:346-355,466-475`). It constructs each defect as a rectangle and rejects piece overlap, contact, or insufficient clearance (`src/validation/validate.rs:251-267,357-373`).

BLF reads `allowed_angles` only for `Profile::Generic`; otherwise it retains its default orientations. Its orientation specs use the allowed list, and generic circles use the first allowed angle because circle orientation does not change their geometry (`src/solvers/blf.rs:411-440`). In generic mode, BLF also seeds its placed-shape state with defect rectangles, so its collision/clearance search avoids them (`src/solvers/blf.rs:26-57`).

The benchmark verifies a candidate in internal form before encoding it, then checks the encoded official geometry before saving (`src/benchmark/runner.rs:595-629`). Saved `.layouts/run-N.json` files are flat official-format submissions, so standalone CLI checks need `--format official`; official geometry validation checks the resulting shape and defect clearance, while the internal bench validation is what checks the rotation values. The fields are activated only by the generic profile; this change does not modify `src/contest/`.
