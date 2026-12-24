#!/usr/bin/env bash
#
# Generate TypeScript bindings for the plan, registry and subscription
# contracts from their built wasm files (#116).
#
# Usage:
#   ./scripts/gen-bindings.sh                # build wasm, then generate
#   SKIP_BUILD=1 ./scripts/gen-bindings.sh   # regenerate from existing wasm
#
# Requirements: the stellar CLI (build + bindings). Node is only needed by
# whoever consumes the generated package, not by this script.
#
# Output lands in bindings/<name>/ (one subdirectory per contract), which is
# git-ignored on purpose: generated bindings are never committed here. The
# web repo (stellar-sub/stellar-subscriptions-web) regenerates or vendors
# them whenever a contract interface changes; see docs/bindings.md.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WASM_DIR="$ROOT/target/wasm32v1-none/release"
OUT_ROOT="$ROOT/bindings"
SKIP_BUILD="${SKIP_BUILD:-0}"

# One entry per deployed contract; the wasm stem doubles as the subdirectory
# name under bindings/.
CONTRACTS=(plan registry subscription)

# Command lines, kept in variables so a stellar CLI rename is a one-line fix
# instead of a hunt through the loop below.
BUILD_CMD=(stellar contract build)
BINDINGS_CMD=(stellar contract bindings typescript)
BINDINGS_WASM_FLAG="--wasm"
BINDINGS_OUTPUT_FLAG="--output-dir"

command -v stellar >/dev/null || {
  echo "error: the stellar CLI is required (https://developers.stellar.org/docs/tools/cli/install-cli)" >&2
  exit 1
}

if [[ "$SKIP_BUILD" != "1" ]]; then
  echo "==> Building contracts..."
  (cd "$ROOT" && "${BUILD_CMD[@]}" >/dev/null)
else
  echo "==> SKIP_BUILD=1: regenerating bindings from existing wasm in $WASM_DIR"
fi

for name in "${CONTRACTS[@]}"; do
  wasm="$WASM_DIR/$name.wasm"
  out="$OUT_ROOT/$name"
  if [[ ! -f "$wasm" ]]; then
    echo "error: wasm not found: $wasm" >&2
    echo "       run './scripts/gen-bindings.sh' without SKIP_BUILD=1, or 'make wasm' first" >&2
    exit 1
  fi
  echo "==> Generating TypeScript bindings for $name..."
  # Generated output only: replace the subdirectory so stale files from a
  # previous generation cannot survive next to fresh ones.
  rm -rf "$out"
  mkdir -p "$out"
  if ! "${BINDINGS_CMD[@]}" \
      "$BINDINGS_WASM_FLAG" "$wasm" \
      "$BINDINGS_OUTPUT_FLAG" "$out"; then
    echo "error: bindings generation failed for $name (wasm: $wasm)" >&2
    exit 1
  fi
  echo "    generated bindings/$name"
done

echo "==> Bindings generated under ${OUT_ROOT#"$ROOT"/}/ for: ${CONTRACTS[*]}"
echo "    The output is not committed; see docs/bindings.md for how the web repo consumes it."
