"""Validate proposal contract JSON files against schemas and semantic rules."""

import json
import math
import sys
from pathlib import Path
from jsonschema import Draft202012Validator, ValidationError

SCHEMAS = {
    "input/2.0": "input_v2.schema.json",
    "layout/2.0": "layout_v2.schema.json",
    "cut_path/2.0": "cut_path.schema.json",
    "prediction/2.0": "prediction.schema.json",
}
SCHEMA_DIR = Path(__file__).resolve().parent


def load_validators():
    validators = {}
    for key, filename in SCHEMAS.items():
        schema = json.loads((SCHEMA_DIR / filename).read_text(encoding="utf-8"))
        validators[key] = Draft202012Validator(schema)
    return validators


def check_semantics(schema_name, data):
    if schema_name == "input/2.0":
        length, width = data["L"], data["W"]
        for zone in data.get("keep_out", []):
            for x, y in zone["polygon"]:
                if not (math.isfinite(x) and math.isfinite(y) and 0 <= x <= length and 0 <= y <= width):
                    return f"keep_out '{zone['id']}' vertex [{x}, {y}] outside [0,{length}]x[0,{width}]"
        for piece in data["pieces"]:
            for deg in piece.get("allowed_rotations", []):
                if not (math.isfinite(deg) and 0 <= deg < 360):
                    return f"piece '{piece['id']}' allowed_rotation {deg} not in [0,360)"
    elif schema_name == "layout/2.0":
        distinct_sets = len({p["set_id"] for p in data["placements"]})
        if data["metrics"]["sets"] != distinct_sets:
            return f"metrics.sets ({data['metrics']['sets']}) != distinct set_id count ({distinct_sets})"
    return None


def _reject_nonfinite(value):
    raise ValueError(f"non-finite JSON constant: {value}")


def validate_file(path, validators):
    try:
        data = json.loads(path.read_text(encoding="utf-8"), parse_constant=_reject_nonfinite)
    except (OSError, json.JSONDecodeError, ValueError) as exc:
        print(f"FAIL {path}: {exc}")
        return False

    if not isinstance(data, dict) or "schema" not in data:
        print(f"SKIP {path}")
        return True

    schema_name = data["schema"]
    if not isinstance(schema_name, str) or schema_name not in validators:
        print(f"FAIL {path}: unknown schema {schema_name!r}")
        return False

    try:
        validators[schema_name].validate(data)
    except ValidationError as exc:
        reason = str(exc.message).splitlines()[0]
        print(f"FAIL {path}: {reason}")
        return False

    error = check_semantics(schema_name, data)
    if error:
        print(f"FAIL {path}: {error}")
        return False

    print(f"OK {path}")
    return True


def collect_targets(args):
    files = []
    missing = []
    for arg in args:
        target = Path(arg)
        if target.is_dir():
            files.extend(sorted(target.rglob("*.json")))
        elif target.is_file():
            files.append(target)
        else:
            missing.append(arg)
    return files, missing


def main(argv):
    if len(argv) < 2:
        print("Usage: python proposal/contracts/check.py <file-or-dir> [...]", file=sys.stderr)
        return 1

    validators = load_validators()
    files, missing = collect_targets(argv[1:])
    all_ok = True
    for item in missing:
        print(f"FAIL {item}: path not found")
        all_ok = False
    for file_path in files:
        if not validate_file(file_path, validators):
            all_ok = False
    return 0 if all_ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
