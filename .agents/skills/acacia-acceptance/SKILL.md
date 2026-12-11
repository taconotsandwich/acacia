---
name: acacia-acceptance
description: Describes Acacia's Cucumber acceptance suite in crates/acacia-acceptance (outside the verifier until its redesign is decided) - the closed scenario catalog and the tags every scenario carries, the environments and targets, fixtures, the evidence files and the acacia-acceptance partition, catalog and summary commands. Use when reading or redesigning acceptance scenarios or evidence.
---

# The acceptance suite

`crates/acacia-acceptance` sits outside the verifier until the user decides
its redesign, so no `just` check, lint, coverage, proof or CI step builds or
runs it. The `acceptance` tier, the `acceptance.*` scenario steps and
`formal.acceptance-summary` are absent from the verifier catalog.

The suite lives in `crates/acacia-acceptance`. The sections below document
the crate's layout, scenario tags, catalog entries and CLI commands.

## Layout

| Path | Holds |
|---|---|
| `tests/features/*.feature` | the Gherkin scenarios |
| `tests/steps/reviewed_*.rs` | the step definitions |
| `tests/acceptance.rs` | the runner (`--test acceptance`) |
| `tests/fixtures/` | local scenario fixtures |
| `src/contract/catalog/checked_in/` | the checked-in scenario catalog, one file per area |
| `tests/integration/feature_contract/schema_lock.rs` | the locked metadata row of every scenario |

## Environments and targets

The runner takes no arguments. It selects scenarios only through
`ACACIA_ACCEPTANCE_AUTOMATION`, `ACACIA_ACCEPTANCE_ENVIRONMENT` and, for the
`platform` environment, `ACACIA_ACCEPTANCE_TARGET`. Because the crate sits
outside the verifier, no `just` recipe invokes it; the table below lists the
environments, targets, host requirements and fixtures the crate defines.

| Environment | Target | Host and needs | Fixtures |
|---|---|---|---|
| `headless` | none | `dev-only-host` | acacia-cli, import worker, test worker |
| `network` | none | `dev-only-host` | none |
| `editor` | none | `dev-only-host`, a Unix editor host | acacia-cli, import worker, editor UI driver |
| `gpu` | none | `dev-only-host`, a GPU | test worker |
| `managed` | none | `dev-only-host`, needs `dotnet` | test worker |
| `platform` | `android-arm64` | `dev-only-host`, the Android toolchain | test worker, import worker |
| `platform` | `web-wasm32` | `web`, the web toolchain | test worker, import worker, wasm-bindgen |
| `platform` | `windows` | `windows`, a Windows device | none |
| `platform` | `ios` | `ios`, an iOS device | device runner, iOS runtime probe |
| `platform` | `android` | `android` | device runner, Android runtime probe |

- Each scenario's `@capability:` tags name what the host must provide. The
  runner probes for them before it runs.
- An `@automation:manual` scenario needs human evidence; the automated
  runner never runs it.

## Scenario tags

Every scenario carries these tags, each once. The feature contract rejects
an unknown tag, an unknown value, a duplicate or a missing tag.

| Tag | Values |
|---|---|
| `@scenario:<id>` | unique id, for example `runtime-play-smoke-001` |
| `@requirement:<id>` | requirement id, for example `runtime.play-mode.snapshot` |
| `@criticality:` | `advisory`, `required`, `critical` |
| `@oracle:` | `bounded-model-check`, `property`, `reference-model`, `round-trip`, `structural-inspection`, `scenario`, `state-transition`, `metamorphic`, `regression-snapshot`, `external-conformance`, `human-review` |
| `@independence:` | `implementation-coupled`, `independently-derived`, `external-authority`, `independent-human-judgment` |
| `@automation:` | `automated`, `manual` |
| clock, exactly one | `@clock:none`, `@clock:wall` or `@timestep:<reduced fraction>` such as `@timestep:1/60` |
| randomness, exactly one | `@randomness:none` or `@seed:<u64>` |
| `@environment:` | `headless`, `editor`, `gpu`, `managed`, `network`, `platform` |
| `@target:` | at most one; the platform target of a `platform` scenario |
| `@adapter:` | one or more; the harness adapters the scenario drives |
| `@capability:` | zero or more; what the host must provide |

The tag parsers are in `src/contract/metadata.rs`; the oracle classes are
`OracleClass` in `crates/acacia-validation/src/model.rs`.

## Adding or changing a scenario

The catalog is closed: a scenario runs only when the code describes it
exactly. In the same commit as the `.feature` change:

1. The scenario's entry in `src/contract/catalog/checked_in/<area>.rs`:
   tags, observations and controls.
2. Its arm in `reviewed_source` (`src/contract/catalog/checked_in.rs`),
   naming its feature file, and in `reviewed_input` when it reads a
   fixture directory.
3. Its row in `tests/integration/feature_contract/schema_lock.rs`. Rows
   carry the feature file and line, so a scenario moved within its file
   changes its row too.
4. Every step resolves to exactly one definition in `tests/steps/`.

## Evidence

The `acacia-acceptance` binary reads NDJSON evidence files under
`target/acacia-dev/evidence/acceptance-<environment>.ndjson` (or
`acceptance-platform-<target>.ndjson` for platform targets). Running it
directly requires local tools (FFmpeg among them) on the path:

```bash
. .config/just/local-env && acacia_local_env "$PWD"
cargo run -p acacia-acceptance --locked -- partition automated/<environment>[/<target>] <evidence file>
cargo run -p acacia-acceptance --locked -- catalog <evidence file>...
cargo run -p acacia-acceptance --locked -- summary <output json>
```

- `partition` checks that one file is the complete, passing evidence of
  that environment and prints its marker.
- `catalog` checks the seven host files together.
- `summary` writes the reviewed corpus summary JSON to `<output json>`.

Source paths in this skill are relative to `crates/acacia-acceptance`;
evidence and `target/` paths to the repository root.
