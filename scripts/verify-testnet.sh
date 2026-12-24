#!/usr/bin/env bash
#
# Prove CAP, INTERVAL and REVOCATION against a live deployment.
#
# Creates fresh subscriptions with the demo identities that deploy.sh made
# (DEMO=1), then tries to break each invariant and checks the contract says no
# with the right error code:
#
#   INTERVAL    a second charge in the same interval           -> #11
#   pause       a charge while paused                          -> #15
#   REVOCATION  a charge, pause, resume or cancel after cancel -> #14
#   CAP         a charge that would pass the cap               -> #12
#   BATCH_CHARGE  one batch_charge over 3 subscriptions charges all 3
#   MERCHANT_END  a charge after merchant_end                      -> #28
#   EXPIRY        a charge after a subscribe_until expiry          -> #30
#
# Usage:
#   ./scripts/verify-testnet.sh                     (after DEMO=1 ./scripts/deploy.sh)
#   ./scripts/verify-testnet.sh --json              emit one JSON object per check
#   ./scripts/verify-testnet.sh --cleanup           cancel all subscriptions this run opened
#   ./scripts/verify-testnet.sh --json --cleanup    both
#
# --json  Prints a JSON array to stdout (human text goes to stderr).
#         Each element has the shape:
#           { "check": "...", "status": "ok"|"fail", "detail": "..." }
#         The final summary element has shape:
#           { "summary": true, "passed": N, "failed": N }
#         The script still exits non-zero when any check fails.
#
# --cleanup  After all checks, cancel every subscription that this invocation
#            opened and left in a non-final state.  Subscriptions that the
#            test already cancelled or exhausted are skipped.
#            Partial failures are reported but do not alter the exit code
#            (cleanup is best-effort).
#
# CI: the keepalive workflow writes .deployments/testnet.env from committed
# public contract ids plus GitHub Actions secrets (or throwaway identities),
# so no secret key material is ever committed to the repository.
#
# Every value may also be supplied through the environment instead of the env
# file: SUBSCRIPTION_CONTRACT_ID, DEMO_TOKEN, DEMO_MERCHANT, DEMO_SUBSCRIBER,
# MERCHANT_IDENTITY, SUBSCRIBER_IDENTITY. Values already set in the environment
# take precedence over the env file.
#
# A rejected call is caught when the CLI simulates it, so nothing is
# submitted and no fee is spent: the rejection is the contract's own answer.
# Successful calls are real transactions; their explorer links are printed.

set -uo pipefail

# ---------------------------------------------------------------------------
# Flag parsing
# ---------------------------------------------------------------------------
JSON_MODE=false
CLEANUP_MODE=false

for arg in "$@"; do
  case "$arg" in
    --json)    JSON_MODE=true ;;
    --cleanup) CLEANUP_MODE=true ;;
    *)
      echo "error: unknown argument '$arg'" >&2
      echo "Usage: $0 [--json] [--cleanup]" >&2
      exit 1
      ;;
  esac
done

NETWORK="${NETWORK:-testnet}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENV_FILE="${ENV_FILE:-$ROOT/.deployments/$NETWORK.env}"
MERCHANT_ID="${MERCHANT_IDENTITY:-subs-demo-merchant}"
SUBSCRIBER_ID="${SUBSCRIBER_IDENTITY:-subs-demo-subscriber}"

# Remember values supplied by the caller so the env file cannot clobber them.
ENV_SUBSCRIPTION_CONTRACT_ID="${SUBSCRIPTION_CONTRACT_ID:-}"
ENV_DEMO_TOKEN="${DEMO_TOKEN:-}"
ENV_DEMO_MERCHANT="${DEMO_MERCHANT:-}"
ENV_DEMO_SUBSCRIBER="${DEMO_SUBSCRIBER:-}"

if [[ -f "$ENV_FILE" ]]; then
  set -a
  # shellcheck disable=SC1090
  source "$ENV_FILE"
  set +a
elif [[ -z "$ENV_SUBSCRIPTION_CONTRACT_ID" || -z "$ENV_DEMO_TOKEN" || -z "$ENV_DEMO_MERCHANT" || -z "$ENV_DEMO_SUBSCRIBER" ]]; then
  echo "error: $ENV_FILE not found. Run: DEMO=1 ./scripts/deploy.sh" >&2
  echo "       (or provide SUBSCRIPTION_CONTRACT_ID, DEMO_TOKEN, DEMO_MERCHANT and DEMO_SUBSCRIBER in the environment)" >&2
  exit 1
fi

# Environment wins over the env file.
[[ -n "$ENV_SUBSCRIPTION_CONTRACT_ID" ]] && SUBSCRIPTION_CONTRACT_ID="$ENV_SUBSCRIPTION_CONTRACT_ID"
[[ -n "$ENV_DEMO_TOKEN" ]] && DEMO_TOKEN="$ENV_DEMO_TOKEN"
[[ -n "$ENV_DEMO_MERCHANT" ]] && DEMO_MERCHANT="$ENV_DEMO_MERCHANT"
[[ -n "$ENV_DEMO_SUBSCRIBER" ]] && DEMO_SUBSCRIBER="$ENV_DEMO_SUBSCRIBER"

: "${SUBSCRIPTION_CONTRACT_ID:?missing SUBSCRIPTION_CONTRACT_ID (run deploy.sh with DEMO=1, or set it in the environment)}"
: "${DEMO_TOKEN:?missing DEMO_TOKEN (run deploy.sh with DEMO=1, or set it in the environment)}"
: "${DEMO_MERCHANT:?missing DEMO_MERCHANT (run deploy.sh with DEMO=1, or set it in the environment)}"
: "${DEMO_SUBSCRIBER:?missing DEMO_SUBSCRIBER (run deploy.sh with DEMO=1, or set it in the environment)}"

PERIOD=10000000 # 1 XLM in stroops
PASSED=0
FAILED=0
LAST_OUT=""

# Tracks every subscription id opened by this run so --cleanup can cancel them.
OPENED_IDS=()

# ---------------------------------------------------------------------------
# JSON helpers
# ---------------------------------------------------------------------------

# Buffer of JSON result objects accumulated during the run.
_JSON_RESULTS=()

# Escape a string for safe embedding inside a JSON double-quoted value.
json_escape() {
  python3 -c "import json,sys; print(json.dumps(sys.argv[1]))" "$1"
}

# Append one result object to the buffer.
# Usage: json_append_result <ok|fail> <check_label> <detail>
json_append_result() {
  local status="$1" label="$2" detail="$3"
  local lj dj
  lj="$(json_escape "$label")"
  dj="$(json_escape "$detail")"
  _JSON_RESULTS+=("{\"check\":$lj,\"status\":\"$status\",\"detail\":$dj}")
}

# Print the full JSON array (results + summary) to stdout.
json_flush() {
  local sep=""
  printf '[\n'
  for obj in "${_JSON_RESULTS[@]}"; do
    printf '%s  %s\n' "$sep" "$obj"
    sep=","
  done
  printf '%s  {"summary":true,"passed":%d,"failed":%d}\n' "$sep" "$PASSED" "$FAILED"
  printf ']\n'
}

# ---------------------------------------------------------------------------
# Core helpers
# ---------------------------------------------------------------------------

invoke() { # invoke <identity> <contract> <fn> [args...]
  local source="$1" id="$2"
  shift 2
  stellar contract invoke --id "$id" --source-account "$source" --network "$NETWORK" -- "$@" 2>&1
}

sub() { invoke "$1" "$SUBSCRIPTION_CONTRACT_ID" "${@:2}"; }

# Read-only call: stdout only. The CLI prints notices to stderr that would
# otherwise end up mixed into the value.
view() { # view <fn> [args...]
  stellar contract invoke --id "$SUBSCRIPTION_CONTRACT_ID" --source-account "$MERCHANT_ID" \
    --network "$NETWORK" -- "$@" 2>/dev/null
}

# Human-readable record helper (always goes to stdout for the human path,
# and to stderr when --json is active so it doesn't contaminate the JSON).
record() { # record <ok|fail> <message> [detail]
  local result="$1" msg="$2" detail="${3:-}"
  if [[ "$1" == ok ]]; then
    PASSED=$((PASSED + 1))
    if $JSON_MODE; then
      echo "  ok    $msg" >&2
      json_append_result "ok" "$msg" "$detail"
    else
      echo "  ok    $msg"
    fi
  else
    FAILED=$((FAILED + 1))
    if $JSON_MODE; then
      echo "  FAIL  $msg" >&2
      json_append_result "fail" "$msg" "$detail"
    else
      echo "  FAIL  $msg"
    fi
  fi
}

expect_ok() { # expect_ok <label> <identity> <fn> [args...]
  local label="$1"
  shift
  local explorer_link=""
  if LAST_OUT="$(sub "$@")"; then
    explorer_link="$(grep -o 'https://stellar.expert/explorer/[a-z]*/tx/[0-9a-f]*' <<<"$LAST_OUT" | tail -1 || true)"
    record ok "$label" "${explorer_link}"
    if ! $JSON_MODE; then
      [[ -n "$explorer_link" ]] && echo "          $explorer_link"
    fi
  else
    record fail "$label (call failed)" "$(echo "$LAST_OUT" | tail -3)"
    if ! $JSON_MODE; then
      sed 's/^/          /' <<<"$LAST_OUT" | tail -3
    fi
  fi
}

expect_reject() { # expect_reject <code> <label> <identity> <fn> [args...]
  local code="$1" label="$2"
  shift 2
  if LAST_OUT="$(sub "$@")"; then
    record fail "$label (call SUCCEEDED; the invariant is broken)" ""
  elif grep -q "Error(Contract, #$code)" <<<"$LAST_OUT"; then
    record ok "$label -> rejected with contract error #$code" "error=#$code"
  else
    record fail "$label (rejected, but not with #$code)" "$(echo "$LAST_OUT" | tail -3)"
    if ! $JSON_MODE; then
      sed 's/^/          /' <<<"$LAST_OUT" | tail -3
    fi
  fi
}

new_subscription() { # new_subscription <interval> <cap>  -> prints the id
  local out
  out="$(sub "$SUBSCRIBER_ID" subscribe \
    --subscriber "$DEMO_SUBSCRIBER" --merchant "$DEMO_MERCHANT" --token "$DEMO_TOKEN" \
    --amount_per_period "$PERIOD" --interval_ledgers "$1" --total_cap "$2" --plan_id 0)" || {
    echo "error: subscribe failed:" >&2
    echo "$out" >&2
    exit 1
  }
  local id
  id="$(tail -n 1 <<<"$out" | tr -d '"')"
  OPENED_IDS+=("$id")
  echo "$id"
}

field() { # field <id> <json-key>
  view get_subscription_by_id --subscription_id "$1" | python3 -c \
    "import json,sys; print(json.load(sys.stdin)['$2'])"
}

charge() { sub "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$1"; }

# ---------------------------------------------------------------------------
# Human-readable header (goes to stderr when --json so stdout stays clean)
# ---------------------------------------------------------------------------
_hdr() {
  if $JSON_MODE; then
    echo "$*" >&2
  else
    echo "$*"
  fi
}

_hdr "Network:      $NETWORK"
_hdr "Subscription: $SUBSCRIPTION_CONTRACT_ID"
_hdr "Merchant:     $DEMO_MERCHANT"
_hdr "Subscriber:   $DEMO_SUBSCRIBER"

# ---------------------------------------------------------------------------
# Test suite
# ---------------------------------------------------------------------------

_hdr ""
_hdr "== INTERVAL, pause and REVOCATION (interval 100,000 ledgers, cap 3 charges)"
A="$(new_subscription 100000 $((3 * PERIOD)))"
_hdr "  subscription #$A created"
expect_ok "first charge succeeds" "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$A"
expect_reject 11 "INTERVAL: second charge in the same interval" "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$A"
expect_ok "subscriber pauses" "$SUBSCRIBER_ID" pause --subscriber "$DEMO_SUBSCRIBER" --subscription_id "$A"
expect_reject 15 "charge while paused" "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$A"
expect_ok "subscriber resumes" "$SUBSCRIBER_ID" resume --subscriber "$DEMO_SUBSCRIBER" --subscription_id "$A"
expect_reject 11 "INTERVAL still holds after resume" "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$A"
expect_reject 10 "merchant cannot cancel for the subscriber" "$MERCHANT_ID" cancel --subscriber "$DEMO_MERCHANT" --subscription_id "$A"
expect_ok "subscriber cancels" "$SUBSCRIBER_ID" cancel --subscriber "$DEMO_SUBSCRIBER" --subscription_id "$A"
expect_reject 14 "REVOCATION: charge after cancel" "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$A"
expect_reject 14 "REVOCATION: resume after cancel" "$SUBSCRIBER_ID" resume --subscriber "$DEMO_SUBSCRIBER" --subscription_id "$A"
expect_reject 14 "REVOCATION: pause after cancel" "$SUBSCRIBER_ID" pause --subscriber "$DEMO_SUBSCRIBER" --subscription_id "$A"
expect_reject 14 "REVOCATION: cancel twice" "$SUBSCRIBER_ID" cancel --subscriber "$DEMO_SUBSCRIBER" --subscription_id "$A"
status="$(field "$A" status)"
[[ "$status" == 2 ]] && record ok "status is Cancelled (2)" "status=$status" || record fail "status is $status, expected 2" "status=$status"
charged="$(field "$A" total_charged)"
[[ "$charged" == "$PERIOD" ]] && record ok "total charged is exactly one period" "total_charged=$charged" || record fail "total charged is $charged" "total_charged=$charged"

_hdr ""
_hdr "== CAP (interval 1 ledger, cap 2.5 charges)"
B="$(new_subscription 1 $((PERIOD * 5 / 2)))"
_hdr "  subscription #$B created"
expect_ok "charge 1 of 2" "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$B"
sleep 8
expect_ok "charge 2 of 2" "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$B"
sleep 8
expect_reject 12 "CAP: a third charge would pass the cap" "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$B"
left="$(view remaining_cap --subscription_id "$B" | tr -d '"')"
[[ "$left" == $((PERIOD / 2)) ]] && record ok "0.5 XLM of cap is left and can never be charged" "remaining_cap=$left" || record fail "remaining cap is $left" "remaining_cap=$left"
chargeable="$(view is_chargeable --subscription_id "$B")"
[[ "$chargeable" == false ]] && record ok "is_chargeable agrees: false" "is_chargeable=false" || record fail "is_chargeable says $chargeable" "is_chargeable=$chargeable"
expect_ok "subscriber cancels the leftover" "$SUBSCRIBER_ID" cancel --subscriber "$DEMO_SUBSCRIBER" --subscription_id "$B"

_hdr ""
_hdr "== BATCH_CHARGE (3 subscriptions, interval 100,000 ledgers, one batch_charge call)"
BA="$(new_subscription 100000 $((3 * PERIOD)))"
BB="$(new_subscription 100000 $((3 * PERIOD)))"
BC="$(new_subscription 100000 $((3 * PERIOD)))"
_hdr "  subscriptions #$BA #$BB #$BC created"
expect_ok "batch_charge of 3 subscriptions" "$MERCHANT_ID" batch_charge --merchant "$DEMO_MERCHANT" --ids "[$BA,$BB,$BC]"
for id in "$BA" "$BB" "$BC"; do
  charged="$(field "$id" total_charged)"
  [[ "$charged" == "$PERIOD" ]] && record ok "#$id charged exactly one period by the batch" "total_charged=$charged" || record fail "#$id total charged is $charged, expected $PERIOD" "total_charged=$charged"
done
for id in "$BA" "$BB" "$BC"; do
  expect_ok "subscriber cancels #$id" "$SUBSCRIBER_ID" cancel --subscriber "$DEMO_SUBSCRIBER" --subscription_id "$id"
done

_hdr ""
_hdr "== MERCHANT_END (charge must fail after the merchant ends a subscription)"
# Error code 28 is SubscriptionMerchantEnded (see contracts/subscription/src/errors.rs).
M="$(new_subscription 100000 $((3 * PERIOD)))"
_hdr "  subscription #$M created"
expect_ok "merchant ends the subscription" "$MERCHANT_ID" merchant_end --merchant "$DEMO_MERCHANT" --subscription_id "$M"
expect_reject 28 "MERCHANT_END: charge after merchant_end" "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$M"
status="$(field "$M" status)"
[[ "$status" == 4 ]] && record ok "status is MerchantEnded (4)" "status=$status" || record fail "status is $status, expected 4" "status=$status"

_hdr ""
_hdr "== EXPIRY (subscribe_until, charge must fail with SubscriptionExpired after expires_at)"
# Error code 30 is SubscriptionExpired (see contracts/subscription/src/errors.rs);
# 28 is SubscriptionMerchantEnded.
RPC_URL="${RPC_URL:-https://soroban-testnet.stellar.org}"
current_ledger() {
  curl -s -X POST "$RPC_URL" -H 'Content-Type: application/json' \
    -d '{"jsonrpc":"2.0","id":1,"method":"getLatestLedger"}' |
    python3 -c "import json,sys; print(json.load(sys.stdin)['result']['sequence'])"
}
EXPIRES_AT=$(($(current_ledger) + 30)) # about 150 seconds ahead
E="$(sub "$SUBSCRIBER_ID" subscribe_until \
  --subscriber "$DEMO_SUBSCRIBER" --merchant "$DEMO_MERCHANT" --token "$DEMO_TOKEN" \
  --amount_per_period "$PERIOD" --interval_ledgers 1 --total_cap $((3 * PERIOD)) \
  --plan_id 0 --expires_at "$EXPIRES_AT" | tail -n 1 | tr -d '"')"
OPENED_IDS+=("$E")
_hdr "  subscription #$E created, expires at ledger $EXPIRES_AT"
expect_ok "charge before expiry succeeds" "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$E"
while [[ "$(current_ledger)" -lt "$EXPIRES_AT" ]]; do sleep 5; done
expect_reject 30 "EXPIRY: charge after expires_at" "$MERCHANT_ID" charge --merchant "$DEMO_MERCHANT" --subscription_id "$E"

# ---------------------------------------------------------------------------
# --cleanup: cancel any subscription this run opened that is still open
# ---------------------------------------------------------------------------
if $CLEANUP_MODE; then
  _hdr ""
  _hdr "== CLEANUP (cancelling subscriptions opened by this run)"
  CLEANUP_OK=0
  CLEANUP_SKIP=0
  CLEANUP_FAIL=0

  for id in "${OPENED_IDS[@]}"; do
    # Fetch current status; skip if already in a final state (Cancelled=2,
    # Exhausted=3, MerchantEnded=4, Expired=5).
    sub_status="$(field "$id" status 2>/dev/null || echo "unknown")"
    if [[ "$sub_status" == 2 || "$sub_status" == 3 || "$sub_status" == 4 || "$sub_status" == 5 ]]; then
      _hdr "  skip  #$id already final (status=$sub_status)"
      CLEANUP_SKIP=$((CLEANUP_SKIP + 1))
      continue
    fi

    if sub "$SUBSCRIBER_ID" cancel --subscriber "$DEMO_SUBSCRIBER" --subscription_id "$id" > /dev/null 2>&1; then
      _hdr "  ok    #$id cancelled"
      CLEANUP_OK=$((CLEANUP_OK + 1))
    else
      _hdr "  FAIL  #$id could not be cancelled (status=$sub_status)"
      CLEANUP_FAIL=$((CLEANUP_FAIL + 1))
    fi
  done
  _hdr "  cleanup: cancelled=$CLEANUP_OK skipped=$CLEANUP_SKIP failed=$CLEANUP_FAIL"
fi

# ---------------------------------------------------------------------------
# Summary
# ---------------------------------------------------------------------------
_hdr ""
_hdr "Result: $PASSED passed, $FAILED failed"

if $JSON_MODE; then
  json_flush
fi

[[ "$FAILED" -eq 0 ]]
