#!/usr/bin/env bash
#
# Deploy the plan, registry and subscription contracts to a Soroban network
# (Testnet by default), initialize them, and link them together.
#
# Usage:
#   ./scripts/deploy.sh
#   NETWORK=testnet IDENTITY=subs-deployer ./scripts/deploy.sh
#   DEMO=1 ./scripts/deploy.sh      # also run a live plan -> subscribe -> charge
#   NETWORK=testnet ./scripts/deploy.sh --verify-only
#   NETWORK=mainnet IDENTITY=... ./scripts/deploy.sh --yes-mainnet
#
# Deploying to mainnet spends real funds and creates live contracts, so the
# mainnet path asks for an explicit confirmation: pass --yes-mainnet, or answer
# the interactive prompt by typing the network name exactly.
#
# Requirements: the stellar CLI, jq (when deploying), and, for Testnet,
# internet access to fund new identities through friendbot.
#
# Linking is one-shot by design: each contract accepts its links exactly
# once and only before its first plan or subscription. So this script always
# deploys fresh instances and links them before anything else touches them.

set -euo pipefail

# ---------------------------------------------------------------------------
# Check all required tools up front, before parsing arguments or building,
# so a missing tool is reported immediately with an install hint instead of
# surfacing midway through a deploy (e.g. right after building, when jq was
# previously only checked after argument parsing).
# ---------------------------------------------------------------------------
missing_tool=0

if ! command -v stellar >/dev/null 2>&1; then
  echo "error: the stellar CLI is required (https://developers.stellar.org/docs/tools/cli)" >&2
  missing_tool=1
fi

if ! command -v jq >/dev/null 2>&1; then
  echo "error: jq is required to verify deployment links" >&2
  echo "       install: apt-get install -y jq   (or: brew install jq)" >&2
  missing_tool=1
fi

if ! rustup target list --installed 2>/dev/null | grep -qx "wasm32v1-none"; then
  echo "error: the wasm32v1-none target is required to build the contracts" >&2
  echo "       install: rustup target add wasm32v1-none" >&2
  missing_tool=1
fi

if [[ "$missing_tool" -eq 1 ]]; then
  exit 1
fi

NETWORK="${NETWORK:-testnet}"
IDENTITY="${IDENTITY:-subs-deployer}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WASM_DIR="$ROOT/target/wasm32v1-none/release"
OUT_FILE="$ROOT/.deployments/$NETWORK.env"
ALLOW_DIRTY=0

ARGS=()
for arg in "$@"; do
  case "$arg" in
    --allow-dirty) ALLOW_DIRTY=1 ;;
    *) ARGS+=("$arg") ;;
  esac
done
set -- "${ARGS[@]}"

case "$#:${1:-}" in
  0:|1:--verify-only) ;;
  *)
    echo "Usage: $0 [--verify-only] [--allow-dirty]" >&2
    exit 2
    ;;
esac

# Flags for fetching deployed wasm (#115). Kept here so a stellar CLI flag
# rename is a one-line fix instead of a hunt through verify_wasm below.
FETCH_ID_FLAG="--id"
FETCH_NETWORK_FLAG="--network"
FETCH_OUT_FLAG="--out-file"

# Argument parsing: --verify-only (read-only check of a past deployment) and
# --yes-mainnet (non-interactive mainnet confirmation) are accepted, alone or
# together, in any order. Anything else prints usage and exits 2.
VERIFY_ONLY=0
YES_MAINNET=0
for arg in "$@"; do
  case "$arg" in
    --verify-only) VERIFY_ONLY=1 ;;
    --yes-mainnet) YES_MAINNET=1 ;;
    *)
      echo "Usage: $0 [--verify-only] [--yes-mainnet]" >&2
      exit 2
      ;;
  esac
done

command -v stellar >/dev/null || {
  echo "error: the stellar CLI is required (https://developers.stellar.org/docs/tools/cli)" >&2
  exit 1
}

# verify_wasm <wasm-name> <contract-id>
#
# Fetch the wasm the network actually stored for the freshly deployed contract
# and compare its sha256 with the locally built wasm (#115). A mismatch means
# the live contract code is not the code from this checkout, so treat it as a
# failed deployment. Failures are fatal: never silence them with `|| true`.
verify_wasm() {
  local wasm_name="$1" contract_id="$2"
  local built="$WASM_DIR/$wasm_name.wasm"
  local temp_file built_hash fetched_hash
  if [[ ! -f "$built" ]]; then
    printf 'error: built wasm not found for %s: %s\n' "$wasm_name" "$built" >&2
    exit 1
  fi
  # The fetched wasm is scratch data: keep it outside the repo tree and remove
  # it on every path, success or failure.
  temp_file="$(mktemp "${TMPDIR:-/tmp}/subs-fetch-$wasm_name.XXXXXX.wasm")"
  if ! stellar contract fetch \
      "$FETCH_ID_FLAG" "$contract_id" \
      "$FETCH_NETWORK_FLAG" "$NETWORK" \
      "$FETCH_OUT_FLAG" "$temp_file"; then
    rm -f "$temp_file"
    printf 'error: could not fetch the deployed wasm for %s (%s) from %s\n' \
      "$wasm_name" "$contract_id" "$NETWORK" >&2
    exit 1
  fi
  built_hash="$(sha256sum "$built" | awk '{print $1}')"
  fetched_hash="$(sha256sum "$temp_file" | awk '{print $1}')"
  rm -f "$temp_file"
  if [[ "$built_hash" != "$fetched_hash" ]]; then
    printf 'error: wasm hash mismatch for %s (%s)\n' "$wasm_name" "$contract_id" >&2
    printf '    built:    %s\n    on-chain: %s\n' "$built_hash" "$fetched_hash" >&2
    exit 1
  fi
  printf '==> wasm hash match for %s (%s): %s\n' "$wasm_name" "$contract_id" "$built_hash"
  printf '    built:   %s\n    on-chain: %s\n' "$built_hash" "$fetched_hash"
}

ensure_identity() {
  # Prints only the address on stdout, because callers capture it; progress
  # goes to stderr.
  local name="$1"
  if ! stellar keys address "$name" >/dev/null 2>&1; then
    echo "==> Generating and funding identity '$name' on $NETWORK..." >&2
    stellar keys generate "$name" --network "$NETWORK" --fund >/dev/null
  fi
  stellar keys address "$name"
}

deploy() {
  # deploy <wasm-name> -> prints the new contract id
  stellar contract deploy \
    --wasm "$WASM_DIR/$1.wasm" \
    --source-account "$IDENTITY" \
    --network "$NETWORK"
}

invoke() {
  # invoke <source-identity> <contract-id> <fn> [args...]
  local source="$1" id="$2"
  shift 2
  stellar contract invoke \
    --id "$id" \
    --source-account "$source" \
    --network "$NETWORK" \
    -- "$@"
}

read_link() {
  stellar contract invoke --id "$1" --source-account "$ADMIN" \
    --network "$NETWORK" --send=no --no-cache -- "$2"
}

require_link() {
  local label="$1" expected="$2" actual="$3"
  if [[ "$actual" != "$expected" ]]; then
    printf 'error: %s mismatch (expected %s, got %s)\n' "$label" "$expected" "$actual" >&2
    exit 1
  fi
}

if [[ "${1:-}" == "--verify-only" ]]; then
if [[ "$VERIFY_ONLY" -eq 1 ]]; then
  if [[ ! -f "$OUT_FILE" ]]; then
    echo "error: deployment file not found: $OUT_FILE" >&2
    exit 1
  fi
  # shellcheck disable=SC1090
  source "$OUT_FILE"
  : "${ADMIN:?missing admin in deployment file}"
  : "${REGISTRY_CONTRACT_ID:?missing registry ID in deployment file}"
  : "${PLAN_CONTRACT_ID:?missing plan ID in deployment file}"
  : "${SUBSCRIPTION_CONTRACT_ID:?missing subscription ID in deployment file}"
  writers="$(read_link "$REGISTRY_CONTRACT_ID" get_writers)"
  plan_registry="$(read_link "$PLAN_CONTRACT_ID" get_registry)"
  subscription_plan="$(read_link "$SUBSCRIPTION_CONTRACT_ID" get_plan_contract)"
  subscription_registry="$(read_link "$SUBSCRIPTION_CONTRACT_ID" get_registry)"
  require_link "Registry subscription writer" "$SUBSCRIPTION_CONTRACT_ID" "$(jq -r '.subscription_contract' <<<"$writers")"
  require_link "Registry plan writer" "$PLAN_CONTRACT_ID" "$(jq -r '.plan_contract' <<<"$writers")"
  require_link "Plan registry" "$REGISTRY_CONTRACT_ID" "$(jq -r '.' <<<"$plan_registry")"
  require_link "Subscription plan" "$PLAN_CONTRACT_ID" "$(jq -r '.' <<<"$subscription_plan")"
  require_link "Subscription registry" "$REGISTRY_CONTRACT_ID" "$(jq -r '.' <<<"$subscription_registry")"
  printf 'Registry writers: %s\nPlan registry: %s\nSubscription plan: %s\nSubscription registry: %s\n' \
    "$writers" "$plan_registry" "$subscription_plan" "$subscription_registry"
  echo "All links verified OK."
  exit 0
fi

if [[ "$ALLOW_DIRTY" -ne 1 ]] && [[ -n "$(cd "$ROOT" && git status --porcelain)" ]]; then
  echo "error: working tree is dirty; refusing to deploy an unverifiable build." >&2
  echo "       commit or stash your changes, or re-run with --allow-dirty." >&2
  exit 1
fi

# Mainnet guard (#114): deploying to mainnet spends real funds and creates
# live contracts, so nothing may be built, funded or deployed until the caller
# confirms. Testnet and any other network value keep their existing
# behaviour, and --verify-only (read-only) exits above, untouched.
ADMIN=""
if [[ "$NETWORK" == "mainnet" ]]; then
  echo "==> MAINNET deployment requested; paying identity: $IDENTITY" >&2
  if [[ "$YES_MAINNET" -eq 0 ]]; then
    printf 'Type the network name exactly ("mainnet") to confirm: ' >&2
    if ! read -r confirmation; then
      echo "error: no mainnet confirmation (stdin closed)" >&2
      mainnet_abort=1
    elif [[ "$confirmation" != "mainnet" ]]; then
      echo "error: mainnet confirmation missing or wrong text" >&2
      mainnet_abort=1
    fi
    if [[ "${mainnet_abort:-0}" -eq 1 ]]; then
      echo "       Deploying to mainnet spends real funds and creates live contracts." >&2
      echo "       Confirm by re-running with --yes-mainnet, or type 'mainnet' at the prompt." >&2
      exit 1
    fi
  fi
  # Confirmation succeeded (flag or prompt). Print the account that will pay
  # by resolving the address only now: resolving is read-only, but identity
  # generation/funding stays with ensure_identity below, after this guard.
  if ADMIN="$(stellar keys address "$IDENTITY" 2>/dev/null)"; then
    echo "==> Paying address: $ADMIN" >&2
  else
    echo "==> Identity '$IDENTITY' has no local key yet; it will be created before deploying" >&2
    ADMIN=""
  fi
fi

echo "==> Network:  $NETWORK"
echo "==> Identity: $IDENTITY"
if [[ -z "$ADMIN" ]]; then
  # Single resolution for the rest of the script: generate/fund only when the
  # address is not known yet (always, except mainnet after the guard above).
  ADMIN="$(ensure_identity "$IDENTITY")"
fi
echo "==> Admin:    $ADMIN"

echo "==> Building contracts..."
(cd "$ROOT" && stellar contract build >/dev/null)

echo "==> Deploying..."
PLAN_ID="$(deploy plan)"
echo "    plan:         $PLAN_ID"
verify_wasm plan "$PLAN_ID"
REGISTRY_ID="$(deploy registry)"
echo "    registry:     $REGISTRY_ID"
verify_wasm registry "$REGISTRY_ID"
SUBSCRIPTION_ID="$(deploy subscription)"
echo "    subscription: $SUBSCRIPTION_ID"
verify_wasm subscription "$SUBSCRIPTION_ID"

echo "==> Initializing..."
invoke "$IDENTITY" "$PLAN_ID" initialize --admin "$ADMIN" >/dev/null
invoke "$IDENTITY" "$REGISTRY_ID" initialize --admin "$ADMIN" >/dev/null
invoke "$IDENTITY" "$SUBSCRIPTION_ID" initialize --admin "$ADMIN" >/dev/null

echo "==> Linking (one-shot, before any plan or subscription exists)..."
invoke "$IDENTITY" "$REGISTRY_ID" set_writers --admin "$ADMIN" \
  --subscription_contract "$SUBSCRIPTION_ID" --plan_contract "$PLAN_ID" >/dev/null
writers="$(read_link "$REGISTRY_ID" get_writers)"
require_link "Registry subscription writer" "$SUBSCRIPTION_ID" "$(jq -r '.subscription_contract' <<<"$writers")"
require_link "Registry plan writer" "$PLAN_ID" "$(jq -r '.plan_contract' <<<"$writers")"
invoke "$IDENTITY" "$PLAN_ID" set_registry --admin "$ADMIN" --registry "$REGISTRY_ID" >/dev/null
plan_registry="$(read_link "$PLAN_ID" get_registry | jq -r '.')"
require_link "Plan registry" "$REGISTRY_ID" "$plan_registry"
invoke "$IDENTITY" "$SUBSCRIPTION_ID" set_plan_contract --admin "$ADMIN" --plan_contract "$PLAN_ID" >/dev/null
subscription_plan="$(read_link "$SUBSCRIPTION_ID" get_plan_contract | jq -r '.')"
require_link "Subscription plan" "$PLAN_ID" "$subscription_plan"
invoke "$IDENTITY" "$SUBSCRIPTION_ID" set_registry --admin "$ADMIN" --registry "$REGISTRY_ID" >/dev/null
subscription_registry="$(read_link "$SUBSCRIPTION_ID" get_registry | jq -r '.')"
require_link "Subscription registry" "$REGISTRY_ID" "$subscription_registry"

BUILD_COMMIT="$(cd "$ROOT" && git rev-parse HEAD)"
BUILD_DIRTY="false"
if [[ -n "$(cd "$ROOT" && git status --porcelain)" ]]; then
  BUILD_DIRTY="true"
fi
BUILD_DATE="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
PLAN_WASM_SHA256="$(sha256sum "$WASM_DIR/plan.wasm" | cut -d' ' -f1)"
REGISTRY_WASM_SHA256="$(sha256sum "$WASM_DIR/registry.wasm" | cut -d' ' -f1)"
SUBSCRIPTION_WASM_SHA256="$(sha256sum "$WASM_DIR/subscription.wasm" | cut -d' ' -f1)"

mkdir -p "$(dirname "$OUT_FILE")"
cat >"$OUT_FILE" <<EOF
NETWORK=$NETWORK
ADMIN=$ADMIN
PLAN_CONTRACT_ID=$PLAN_ID
REGISTRY_CONTRACT_ID=$REGISTRY_ID
SUBSCRIPTION_CONTRACT_ID=$SUBSCRIPTION_ID
BUILD_COMMIT=$BUILD_COMMIT
BUILD_DIRTY=$BUILD_DIRTY
BUILD_DATE=$BUILD_DATE
PLAN_WASM_SHA256=$PLAN_WASM_SHA256
REGISTRY_WASM_SHA256=$REGISTRY_WASM_SHA256
SUBSCRIPTION_WASM_SHA256=$SUBSCRIPTION_WASM_SHA256
EOF

if [[ "${DEMO:-0}" == "1" ]]; then
  echo "==> Demo: plan -> subscribe -> charge with native XLM..."
  XLM_ID="$(stellar contract id asset --asset native --network "$NETWORK")"
  MERCHANT="$(ensure_identity subs-demo-merchant)"
  SUBSCRIBER="$(ensure_identity subs-demo-subscriber)"

  # 1 XLM every 720 ledgers (about an hour), capped at 12 XLM.
  AMOUNT=10000000
  INTERVAL=720
  CAP=120000000

  DEMO_PLAN="$(invoke subs-demo-merchant "$PLAN_ID" create_plan \
    --merchant "$MERCHANT" --name "Demo hourly" --token "$XLM_ID" \
    --amount_per_period "$AMOUNT" --interval_ledgers "$INTERVAL" --default_cap "$CAP")"
  echo "    plan id:         $DEMO_PLAN"

  DEMO_SUB="$(invoke subs-demo-subscriber "$SUBSCRIPTION_ID" subscribe \
    --subscriber "$SUBSCRIBER" --merchant "$MERCHANT" --token "$XLM_ID" \
    --amount_per_period "$AMOUNT" --interval_ledgers "$INTERVAL" --total_cap "$CAP" \
    --plan_id "$DEMO_PLAN")"
  echo "    subscription id: $DEMO_SUB"

  invoke subs-demo-merchant "$SUBSCRIPTION_ID" charge \
    --merchant "$MERCHANT" --subscription_id "$DEMO_SUB" >/dev/null
  echo "    charged once"

  echo "    second charge in the same interval (must be rejected):"
  if invoke subs-demo-merchant "$SUBSCRIPTION_ID" charge \
    --merchant "$MERCHANT" --subscription_id "$DEMO_SUB" >/dev/null 2>&1; then
    echo "error: INTERVAL invariant violated on $NETWORK" >&2
    exit 1
  fi
  echo "    rejected, as required"

  echo "    registry stats:"
  invoke "$IDENTITY" "$REGISTRY_ID" get_stats

  cat >>"$OUT_FILE" <<EOF
DEMO_TOKEN=$XLM_ID
DEMO_MERCHANT=$MERCHANT
DEMO_SUBSCRIBER=$SUBSCRIBER
DEMO_PLAN_ID=$DEMO_PLAN
DEMO_SUBSCRIPTION_ID=$DEMO_SUB
EOF
fi

cat <<EOF

============================================================
  Deployment complete on $NETWORK
============================================================
  Admin:         $ADMIN
  plan:          $PLAN_ID
  registry:      $REGISTRY_ID
  subscription:  $SUBSCRIPTION_ID
============================================================
Contract ids written to ${OUT_FILE#"$ROOT"/}
Record them in DEPLOYMENTS.md.
EOF
