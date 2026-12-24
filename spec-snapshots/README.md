# Contract spec snapshots

Each `<name>.spec.json` here is meant to be the real output of:

```bash
stellar contract info interface --wasm target/wasm32v1-none/release/<name>.wasm --output json
```

captured right after a known-good `make wasm` build, so `scripts/check-contract-spec.sh`
can catch an entry-point signature changing (new function, changed argument
type, removed function) without the fuzz targets, `examples/` or the web
client being updated to match.

## Current status: not yet seeded

These three files are currently placeholders (`"__PLACEHOLDER_NOT_YET_SEEDED__": true`),
**not real spec data** — they were not fabricated, because committing an
invented "golden" value here would be worse than an honest placeholder: a
future contributor could trust a fake baseline as real.

To seed the real baseline, a human with real build tooling (this cannot be
done from a sandboxed, no-build-tools environment) needs to:

1. Check out a known-good commit of `main`.
2. Run `make wasm` to build the three contracts.
3. Run `./scripts/check-contract-spec.sh --update` to overwrite these three
   files with the real, current compiled interface.
4. Review the diff (it will be large, going from a placeholder to real
   content) and commit it.
5. From then on, `./scripts/check-contract-spec.sh` (no `--update`) will do
   a real check against this committed baseline.

Until this is done, `scripts/check-contract-spec.sh` treats a placeholder
file as "not yet seeded" and skips it with a loud warning rather than
failing CI on a gap it cannot close by itself.
