# TypeScript Bindings

The contracts expose a generated TypeScript client instead of asking every
consumer to hand-write XDR decoders. This document explains how the bindings
are produced, where they land, and how the web repository consumes them.

## Prerequisites

- The [stellar CLI](https://developers.stellar.org/docs/tools/cli/install-cli):
  it builds the wasm (`stellar contract build`) and generates the bindings
  (`stellar contract bindings typescript`). Check with `stellar --version`.
- Node.js is only needed by the repo that consumes the generated package; the
  generation script itself runs without Node.

## Regenerating bindings

Run the helper script from the repository root:

```bash
./scripts/gen-bindings.sh
```

It builds the contracts first (`stellar contract build` at the repo root) and
then generates bindings for each of the three contracts — `plan`, `registry`
and `subscription` — from the wasm files the build produced under
`target/wasm32v1-none/release/<name>.wasm`.

To regenerate from wasm that already exists, for example right after a `make
wasm` run, skip the build step:

```bash
SKIP_BUILD=1 ./scripts/gen-bindings.sh
```

Run the script after any change to a contract's public interface: a new entry
point, changed argument or return types, or a new event. The script exits
non-zero with a clear message if a wasm file is missing or bindings generation
fails for any contract.

## Where the output lands

Each contract's bindings are written to their own subdirectory of the ignored
`bindings/` directory:

```
bindings/
  plan/          TypeScript client + types for the plan contract
  registry/      TypeScript client + types for the registry contract
  subscription/  TypeScript client + types for the subscription contract
```

The generated output is never committed to this repository: `bindings/` is in
`.gitignore`. Consumers regenerate from source instead of tracking generated
code here, so a checkout never carries stale bindings.

## How the web repository consumes them

The web repository ([stellar-sub/stellar-subscriptions-web](https://github.com/stellar-sub/stellar-subscriptions-web))
uses these bindings as its contract client:

1. Run `./scripts/gen-bindings.sh` in this repository, at the commit or tag the
   web repo targets for its deployed contract ids.
2. Copy or vendor the generated `bindings/<name>` directory (typically
   `bindings/subscription` first, plus `bindings/plan` and `bindings/registry`
   where the UI reads plans or registry views) into the web repository's
   generated-code location.
3. Import the generated client and types from that vendored directory instead
   of hand-writing decoders for subscription statuses, plan fields or registry
   views. The generated types are the source of truth for argument and return
   shapes.
4. Re-run the script and re-vendor the output whenever a contract interface
   changes.

Generated bindings stay compatible across additive changes: error codes and
status discriminants are append-only by the rules in
[CONTRIBUTING.md](../CONTRIBUTING.md) and errors are additionally documented in
[errors.md](errors.md). A regenerated client therefore keeps existing call
sites working; new variants simply appear as additional values.
