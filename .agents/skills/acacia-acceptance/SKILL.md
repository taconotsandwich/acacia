---
name: acacia-acceptance
description: Runs and extends Acacia's Cucumber acceptance suite in crates/acacia-acceptance - the closed scenario catalog and the tags every scenario carries, the environments and their acceptance.* steps, fixtures, the evidence files and the acacia-acceptance partition, catalog and summary commands. Use when running acceptance scenarios, adding or editing a scenario, or reading acceptance evidence.
---

# The acceptance suite

The suite lives in `crates/acacia-acceptance`. It has no recipe of its own:
every run is a `just check` step in the `acceptance` tier, so the
acacia-check skill (`.agents/skills/acacia-check/SKILL.md`) covers tiers,
host gates, logs and the summary line.

## Layout

| Path | Holds |
|---|---|
| `tests/features/*.feature` | the Gherkin scenarios |
| `tests/steps/reviewed_*.rs` | the step definitions |
| `tests/acceptance.rs` | the runner (`--test acceptance`) |
| `tests/fixtures/` | local scenario fixtures |
| `src/contract/catalog/checked_in/` | the checked-in scenario catalog, one file per area |
| `tests/integration/feature_contract/schema_lock.rs` | the locked metadata row of every scenario |

## Running it

The runner takes no arguments. It selects scenarios only through
`ACACIA_ACCEPTANCE_AUTOMATION`, `ACACIA_ACCEPTANCE_ENVIRONMENT` and, for the
`platform` environment, `ACACIA_ACCEPTANCE_TARGET`, which each step sets.
So the unit you run is one environment, through its step:

```bash
just plan acceptance                                              # what this host runs
just check acceptance --step acceptance.automated-headless-scenarios
just check acceptance --step acceptance.feature-contract
```

The step builds its fixtures first (its producers), runs the scenarios of
its environment one at a time, then checks the evidence file it wrote.

The crate's `default` turns on every engine package. Build or lint its
library, binaries and benches by hand at the change's engine profile, with
`--no-default-features --features "harness,facade,$enabled"` from
`just packages plan` (`.agents/skills/acacia-packages/SKILL.md`, section 2).
Its integration tests build only with every package; run them through
their steps. The evidence commands below run as the steps run them.

| Step | Environment / target | Host gate and needs | Fixtures |
|---|---|---|---|
| `acceptance.automated-headless-scenarios` | `headless` | `dev-only-host` | acacia-cli, import worker, test worker |
| `acceptance.automated-network-scenarios` | `network` | `dev-only-host` | none |
| `acceptance.automated-editor-scenarios` | `editor` | `dev-only-host`, a Unix editor host | acacia-cli, import worker, editor UI driver |
| `acceptance.automated-gpu-scenarios` | `gpu` | `dev-only-host`, a GPU | test worker |
| `acceptance.automated-managed-scenarios` | `managed` | `dev-only-host`, needs `dotnet` | test worker |
| `acceptance.automated-platform-android-arm64-scenarios` | `platform` / `android-arm64` | `dev-only-host`, the Android toolchain | test worker, import worker |
| `acceptance.automated-platform-web-wasm32-scenarios` | `platform` / `web-wasm32` | `web`, the web toolchain | test worker, import worker, wasm-bindgen |
| `acceptance.automated-platform-windows-scenarios` | `platform` / `windows` | `windows`, a Windows device; optional | none |
| `acceptance.automated-platform-ios-scenarios` | `platform` / `ios` | `ios`, an iOS device; optional | device runner, iOS runtime probe |
| `acceptance.automated-platform-android-scenarios` | `platform` / `android` | `android` | device runner, Android runtime probe |

- `acceptance.host-catalog` runs the first seven steps, then checks their
  seven evidence files together as one host's catalog.
- `acceptance.feature-contract` checks the feature files against the
  catalog, the tag schema, the schema lock and the step definitions,
  without running a scenario. It is the cheap check after editing a
  `.feature` file.
- The Android device step is not in the `acceptance` tier; select it with
  the `android` tier.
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

Then run `acceptance.feature-contract`, and the step of the scenario's
environment.

## Evidence

Each environment step writes
`target/acacia-dev/evidence/acceptance-<environment>.ndjson`, or
`acceptance-platform-<target>.ndjson` for the platform steps, and deletes
the old file first. The `acacia-acceptance` binary reads them. The steps
run it with the local tools (FFmpeg among them) on the path; by hand, load
them first in a bash shell from the checkout root:

```bash
. .config/just/local-env && acacia_local_env "$PWD"
cargo run -p acacia-acceptance --locked -- partition automated/<environment>[/<target>] <evidence file>
cargo run -p acacia-acceptance --locked -- catalog <evidence file>...
cargo run -p acacia-acceptance --locked -- summary <output json>
```

- `partition` checks that one file is the complete, passing evidence of
  that environment and prints its marker.
- `catalog` checks the seven host files together, as
  `acceptance.host-catalog` does.
- `summary` writes the reviewed corpus summary for the formal catalog. The
  `formal.acceptance-summary` step writes it to
  `target/acacia-dev/formal/acceptance-summary.json`.

Source paths in this skill are relative to `crates/acacia-acceptance`;
evidence and `target/` paths to the repository root.
