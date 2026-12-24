#!/usr/bin/env bash
#
# Confirm the wasm hash recorded in DEPLOYMENTS.md for each contract still
# matches what is actually live on the network, by fetching each contract's
# deployed wasm and hashing it.
#
# Usage:
#   ./scripts/check-deployed-wasm.sh              # checks the "current" table
#   NETWORK=testnet ./scripts/check-deployed-wasm.sh
#
# Requirements: the stellar CLI (for `stellar contract fetch`, which pulls
# the ContractCode ledger entry via RPC and writes it to a local file) and
# sha256sum.
#
# This only checks the contract ids and hashes recorded in the "Stellar
# Testnet — current" table at the top of DEPLOYMENTS.md. It intentionally
# does not touch the "Pending" section's TODO placeholders.

set -euo pipefail

NETWORK="${NETWORK:-testnet}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEPLOYMENTS_FILE="$ROOT/DEPLOYMENTS.md"

command -v stellar >/dev/null || {
  echo "error: the stellar CLI is required (https://developers.stellar.org/docs/tools/cli)" >&2
  exit 1
}

[[ -f "$DEPLOYMENTS_FILE" ]] || {
  echo "error: $DEPLOYMENTS_FILE not found" >&2
  exit 1
}

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

# Pull the "Contract | Contract id | Wasm hash" rows out of the first table
# that has that header, i.e. the "Stellar Testnet — current" table. Each
# matched line looks like:
#   | Subscription | [`CAW5...`](https://...) | `9eb0...` |
mapfile -t ROWS < <(
  awk '
    /^\| Contract \| Contract id \| Wasm hash \|$/ { if (!done) { in_table = 1 }; next }
    in_table && /^\|---/ { next }
    in_table && /^\|/ { print; next }
    in_table { in_table = 0; done = 1 }
  ' "$DEPLOYMENTS_FILE"
)

if [[ ${#ROWS[@]} -eq 0 ]]; then
  echo "error: no contract rows found in $DEPLOYMENTS_FILE" >&2
  exit 1
fi

FAILED=0

for row in "${ROWS[@]}"; do
  # Extract: name | contract id (first backtick-quoted token) | recorded hash
  # (second backtick-quoted token).
  name="$(awk -F'|' '{gsub(/^ +| +$/, "", $2); print $2}' <<<"$row")"
  contract_id="$(grep -oP '(?<=`)[A-Z0-9]{56}(?=`)' <<<"$row" | head -n1)"
  recorded_hash="$(grep -oP '(?<=`)[0-9a-f]{40,}(?=`)' <<<"$row" | head -n1)"

  if [[ -z "$contract_id" || -z "$recorded_hash" ]]; then
    echo "warn: could not parse contract id / hash from row: $row" >&2
    continue
  fi

  echo "==> Checking $name ($contract_id) on $NETWORK..." >&2

  wasm_path="$TMP_DIR/$name.wasm"
  if ! stellar contract fetch \
      --id "$contract_id" \
      --network "$NETWORK" \
      --out-file "$wasm_path" >/dev/null 2>"$TMP_DIR/$name.err"; then
    echo "MISMATCH: $name ($contract_id): could not fetch deployed wasm:" >&2
    sed 's/^/    /' "$TMP_DIR/$name.err" >&2
    FAILED=1
    continue
  fi

  live_hash="$(sha256sum "$wasm_path" | awk '{print $1}')"

  if [[ "$live_hash" != "$recorded_hash" ]]; then
    echo "MISMATCH: $name ($contract_id)" >&2
    echo "    recorded in DEPLOYMENTS.md: $recorded_hash" >&2
    echo "    live on $NETWORK:           $live_hash" >&2
    FAILED=1
  else
    echo "    OK: $live_hash" >&2
  fi
done

if [[ "$FAILED" -ne 0 ]]; then
  echo "" >&2
  echo "One or more deployed contracts do not match DEPLOYMENTS.md. Either the" >&2
  echo "live deployment has drifted from what's recorded, or DEPLOYMENTS.md is" >&2
  echo "stale. Investigate before trusting the recorded hashes." >&2
  exit 1
fi

echo "All recorded wasm hashes match what is live on $NETWORK." >&2
