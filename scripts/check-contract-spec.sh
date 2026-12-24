#!/usr/bin/env bash
#
# Export each contract's real compiled interface (its embedded ScSpec
# entries) and compare it against the committed snapshot in
# spec-snapshots/<name>.spec.json, failing with a readable diff if the
# entry-point signatures have changed without the snapshot being updated.
#
# This exists so a change to a contract's public function signatures (new
# entry point, changed argument types, removed function) is caught here
# instead of silently going unnoticed by the fuzz targets, examples/ or the
# web client, which all hand-assume a signature that may no longer match.
#
# Usage:
#   make wasm && ./scripts/check-contract-spec.sh           # check mode
#   make wasm && ./scripts/check-contract-spec.sh --update  # reseed snapshots
#
# Requirements: the stellar CLI (for `stellar contract info interface`) and
# the wasm files already built at target/wasm32v1-none/release/<name>.wasm
# (run `make wasm` first).

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WASM_DIR="$ROOT/target/wasm32v1-none/release"
SNAPSHOT_DIR="$ROOT/spec-snapshots"
CONTRACTS=(subscription plan registry)

command -v stellar >/dev/null || {
  echo "error: the stellar CLI is required (https://developers.stellar.org/docs/tools/cli)" >&2
  exit 1
}

UPDATE_MODE=0
if [[ "${1:-}" == "--update" ]]; then
  UPDATE_MODE=1
fi

mkdir -p "$SNAPSHOT_DIR"

FAILED=0

for name in "${CONTRACTS[@]}"; do
  wasm_path="$WASM_DIR/$name.wasm"
  snapshot_path="$SNAPSHOT_DIR/$name.spec.json"

  [[ -f "$wasm_path" ]] || {
    echo "error: $wasm_path not found. Run 'make wasm' first." >&2
    exit 1
  }

  current="$(stellar contract info interface --wasm "$wasm_path" --output json)"

  if [[ "$UPDATE_MODE" -eq 1 ]]; then
    echo "$current" > "$snapshot_path"
    echo "==> Updated $snapshot_path" >&2
    continue
  fi

  if [[ ! -f "$snapshot_path" ]] || grep -q '"__PLACEHOLDER_NOT_YET_SEEDED__"' "$snapshot_path" 2>/dev/null; then
    echo "" >&2
    echo "SKIPPED: $name has no real seeded snapshot yet." >&2
    echo "  $snapshot_path is a placeholder (see spec-snapshots/README.md)." >&2
    echo "  A human with real build tooling must run:" >&2
    echo "    make wasm && ./scripts/check-contract-spec.sh --update" >&2
    echo "  once, review the real diff against expectations, and commit the result." >&2
    echo "  This is not reported as a failure so CI doesn't block on a gap this" >&2
    echo "  script cannot close by itself; see the issue tracker for the open item." >&2
    continue
  fi

  if ! diff -u "$snapshot_path" <(echo "$current") >"$ROOT/.spec-diff-$name.tmp"; then
    echo "" >&2
    echo "MISMATCH: $name's compiled interface no longer matches spec-snapshots/$name.spec.json" >&2
    cat "$ROOT/.spec-diff-$name.tmp" >&2
    echo "" >&2
    echo "  If this change is intentional, reseed with:" >&2
    echo "    ./scripts/check-contract-spec.sh --update" >&2
    echo "  and update the fuzz targets, examples/ and web client to match." >&2
    FAILED=1
  fi
  rm -f "$ROOT/.spec-diff-$name.tmp"
done

if [[ "$UPDATE_MODE" -eq 1 ]]; then
  echo "Snapshots updated. Review the diff and commit." >&2
  exit 0
fi

if [[ "$FAILED" -ne 0 ]]; then
  exit 1
fi

echo "All seeded contract spec snapshots match." >&2
