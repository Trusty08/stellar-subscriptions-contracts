#!/usr/bin/env bash
# scripts/check-wasm-size.sh
#
# Compare each contract's compiled wasm against its budget, warn near the limit,
# and fail if any contract exceeds it.
#
# Usage:
#   scripts/check-wasm-size.sh              # check mode (default)
#   scripts/check-wasm-size.sh --update     # set budgets to current sizes plus margin
#   scripts/check-wasm-size.sh --json       # check mode, machine-readable JSON output
#
# The wasm files must already exist at:
#   target/wasm32v1-none/release/<name>.wasm
#
# Run `make wasm` first if they are missing.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUDGET_FILE="$REPO_ROOT/.github/wasm-size-budget.json"
WASM_DIR="$REPO_ROOT/target/wasm32v1-none/release"
JSON_MODE=0

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------

die() { echo "ERROR: $*" >&2; exit 1; }

require_cmd() {
  command -v "$1" >/dev/null 2>&1 || die "'$1' is required but not found. Install it and retry."
}

UPDATE_MODE=0
usage() {
  printf 'Usage: %s [--update | --json]\n' "${BASH_SOURCE[0]}" >&2
  printf '  --update  rewrite the budget file with current sizes\n' >&2
  printf '  --json    emit check results as JSON\n' >&2
}

for arg in "$@"; do
  case "$arg" in
    --update) UPDATE_MODE=1 ;;
    --json) JSON_MODE=1 ;;
    *)
      echo "ERROR: unknown option: $arg" >&2
      usage
      exit 2
      ;;
  esac
done

if [[ $UPDATE_MODE -eq 1 && $JSON_MODE -eq 1 ]]; then
  echo "ERROR: --update and --json cannot be used together" >&2
  usage
  exit 2
fi

require_cmd jq
BUDGET_MARGIN=$(jq -r '.budget_margin_bytes // empty' "$BUDGET_FILE")
WARN_THRESHOLD=$(jq -r '.warn_threshold_bytes // empty' "$BUDGET_FILE")
[[ "$BUDGET_MARGIN" =~ ^[0-9]+$ ]] || die "budget_margin_bytes must be a non-negative integer in $BUDGET_FILE"
[[ "$WARN_THRESHOLD" =~ ^[0-9]+$ ]] || die "warn_threshold_bytes must be a non-negative integer in $BUDGET_FILE"

# ---------------------------------------------------------------------------
# Build contract list from the budget file
# ---------------------------------------------------------------------------

mapfile -t CONTRACTS < <(jq -r '.contracts | keys[]' "$BUDGET_FILE")

if [[ ${#CONTRACTS[@]} -eq 0 ]]; then
  die "No contracts found in $BUDGET_FILE"
fi

# ---------------------------------------------------------------------------
# --update mode: rewrite budget file with current sizes
# ---------------------------------------------------------------------------

if [[ $UPDATE_MODE -eq 1 ]]; then
  echo "Updating $BUDGET_FILE with current wasm sizes plus ${BUDGET_MARGIN}-byte margin..."
  UPDATED="$BUDGET_FILE"
  echo "Updating $BUDGET_FILE with current wasm sizes..."
  for contract in "${CONTRACTS[@]}"; do
    wasm_file="$WASM_DIR/${contract}.wasm"
    [[ -f "$wasm_file" ]] || die "wasm not found: $wasm_file  (run 'make wasm' first)"
    actual=$(wc -c < "$wasm_file")
    budget=$((actual + BUDGET_MARGIN))
    BUDGET_FILE_CONTENTS=$(jq \
      --arg contract "$contract" \
      --argjson size "$budget" \
      '.contracts[$contract].budget_bytes = $size' \
      "$BUDGET_FILE")
    echo "$BUDGET_FILE_CONTENTS" > "$BUDGET_FILE"
    echo "  $contract: $actual bytes + $BUDGET_MARGIN margin = $budget bytes"
  done
  echo "Done. Commit the updated $BUDGET_FILE with a note explaining the size change."
  exit 0
fi

# ---------------------------------------------------------------------------
# Check mode: compare actual sizes against budgets
# ---------------------------------------------------------------------------

PASS=1
JSON_ENTRIES=()

if [[ $JSON_MODE -eq 0 ]]; then
  printf "\n%-20s %12s %12s %10s\n" "CONTRACT" "ACTUAL (B)" "BUDGET (B)" "STATUS"
  printf "%s\n" "------------------------------------------------------------"
fi

for contract in "${CONTRACTS[@]}"; do
  wasm_file="$WASM_DIR/${contract}.wasm"
  [[ -f "$wasm_file" ]] || die "wasm not found: $wasm_file  (run 'make wasm' first)"

  actual=$(wc -c < "$wasm_file")
  budget=$(jq -r --arg c "$contract" '.contracts[$c].budget_bytes' "$BUDGET_FILE")

  if [[ "$budget" == "null" ]]; then
    die "No budget entry for contract '$contract' in $BUDGET_FILE"
  fi

  near_budget="false"
  if (( actual <= budget )); then
    over=""
    over_budget="false"
    if (( budget - actual <= WARN_THRESHOLD )); then
      status="WARNING"
      near_budget="true"
      echo "WARNING: $contract wasm is $((budget - actual)) bytes below its $budget-byte budget." >&2
    else
      status="OK"
    fi
  else
    status="OVER BUDGET"
    over=" (+$(( actual - budget )) B)"
    over_budget="true"
    PASS=0
  fi

  if [[ $JSON_MODE -eq 1 ]]; then
    JSON_ENTRIES+=("$(jq -n \
      --arg contract "$contract" \
      --argjson size_bytes "$actual" \
      --argjson budget_bytes "$budget" \
      --argjson over_budget "$over_budget" \
      --argjson near_budget "$near_budget" \
      '{contract: $contract, size_bytes: $size_bytes, budget_bytes: $budget_bytes, over_budget: $over_budget, near_budget: $near_budget}')")
  else
    printf "%-20s %12d %12d %10s%s\n" "$contract" "$actual" "$budget" "$status" "$over"
  fi
done

if [[ $JSON_MODE -eq 1 ]]; then
  printf '%s\n' "${JSON_ENTRIES[@]}" | jq -s '.'
  exit $(( PASS == 1 ? 0 : 1 ))
fi

printf "%s\n\n" "------------------------------------------------------------"

if [[ $PASS -eq 0 ]]; then
  echo "FAIL: One or more contracts exceed their wasm size budget."
  echo "  • If the growth is intentional, run:  scripts/check-wasm-size.sh --update"
  echo "    and commit the updated .github/wasm-size-budget.json with a PR comment"
  echo "    explaining why the extra bytes are worth it."
  echo "  • Otherwise, reduce the contract's footprint before merging."
  exit 1
else
  echo "All contracts are within their wasm size budget."
  exit 0
fi
