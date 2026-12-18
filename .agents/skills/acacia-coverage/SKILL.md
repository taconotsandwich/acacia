---
name: acacia-coverage
description: Measures Acacia's Rust and C# test coverage with just coverage - selection through the just check tiers and filters, the rust, dotnet, check, html and open actions, the 66 percent line floor, the steps a report leaves out, the files it ignores, and where reports and logs land. Use when collecting coverage, checking the floor, or reading a coverage report.
---

# Coverage

```bash
just coverage [rust|dotnet|check|html|open] [<tier>...] [--only <text>]... [--step <id>]... [--engine-profile <selector>]
```

The action defaults to `rust`. `--profile` records the run's CPU, memory
and disk use, as for `just check`. Coverage needs `jq` and
`cargo-llvm-cov`, both pinned in `.config/dev-tools.toml`.

## Selection

Coverage runs the test steps of `just check`, so it scopes by platform the
same way (`.agents/skills/acacia-check/SKILL.md`):

- No tier selects the justfile's `host-tiers`. The `cross-tiers` are always
  skipped.
- Host gates leave out the steps this machine can't run.
- `--only` and `--step` filter as in `just check`.
- `--engine-profile <selector>` forwards the engine profile to every `just
  plan` and `just check` call. Without it, coverage runs at run-steps'
  default, `core`, and names it (`core (default, 1 package)`). During
  development name `core` or the comma list of the engine packages the
  change is in.
- `rust` and the report actions keep the `libtest` and `nextest` steps;
  `dotnet` keeps the `dotnet` steps. Their producers still run first.
- The run always uses `--keep-going`: a failed step doesn't stop the rest.

## Actions

| Action | Does |
|---|---|
| `rust` | runs the selected Rust test steps instrumented, then writes the lcov file and the summary, and prints the summary |
| `check` | `rust`, then fails when the line coverage of the report is below 66 % |
| `html` | `rust`, then renders the HTML report |
| `open` | `html`, then opens its `index.html` |
| `dotnet` | runs the selected C# test steps with the `XPlat Code Coverage` collector |

`rust` takes the instrumented build's environment from
`cargo llvm-cov show-env`, with `CARGO_TARGET_DIR` at `target/coverage` and
dev-profile debug info off, and clears earlier coverage data with
`cargo llvm-cov clean --workspace`. It hands that environment to the
selected test steps alone, through `just check --env`: their producers,
the probes and the check itself build and run as in a plain `just check`,
so they are neither measured nor rebuilt instrumented. A producer that
stages the import worker beside the steps' test executables finds them in
`target/coverage`, through the JSON copy described in acacia-check. The
selected steps' test executables stay after the run, for the report.
Before any report, the run's raw profiles are merged once into one,
`target/coverage/merged.profraw`, on as many threads as the host profile's
cargo jobs (each merge thread holds a copy of the profile); every report
reads that one. The reports are written even when steps fail. The exit status is the run's
first, then the merge's (a failed merge writes no report), then the
reports'. A selection `just plan` refuses ends the recipe
before it cleans anything.

`dotnet` passes the collector to the selected `dotnet test` steps the same
way, as MSBuild environment properties: `VSTestCollect`, `VSTestSetting`
(pointing at `dotnet/coverlet.runsettings`, Cobertura output without test
assemblies or generated code) and `VSTestResultsDirectory`. It has no floor
and no summary.

`check` applies the 66% line floor to the engine profile and selection that
ran, printing `coverage: line floor 66% met for engine profile <label>
([<source>, ]<n> packages)` on pass or `coverage: line floor 66% failed for
engine profile ...` on failure. The full-repository floor verdict needs
`--engine-profile full`, named, and is raised with the integrator before it
runs; for an ad-hoc scoped check without a floor gate use `rust`.

## What a report leaves out

- **Steps that pin their own target.** A step whose recipe sets
  `CARGO_TARGET_DIR` in an `[env]` attribute builds outside the coverage
  target. It runs, but nothing it covers is measured. After the run the
  recipe prints them: `not in the coverage report: <ids>`.
- **Ignored files.** The report drops every file under `bindings/output/`,
  `crates/acacia-bindgen/`, a `-derive/` crate, or a `test/` or `tests/`
  directory (`coverage-ignore` in `.config/just/coverage.just`).
- **Other hosts and the cross tiers.** Code only their steps test is
  uncovered on this machine.
- **Excluded packages.** Any package excluded from the verifier has no test
  step and is not built or measured.

## Where it lands

| Path | Holds |
|---|---|
| `target/coverage` | the instrumented build and its profile data |
| `target/coverage/logs/rust`, `target/coverage/logs/dotnet` | one log per step, as for `just check` |
| `coverage/rust/lcov.info` | the lcov report |
| `coverage/rust/summary.txt` | `cargo llvm-cov report --summary-only`: one row per file, the total, and `coverage: engine profile <label> ([<source>, ]<n> packages)` |
| `coverage/rust/html` | the HTML report (`html`, `open`) |
| `coverage/dotnet` | the collector's Cobertura files |

Read the run-steps summary line of the inner `just check` before the
report: a failed step's tests count as uncovered.

The collector rewrites the assemblies it measures, so a C# test that reads
their IL or constants can fail only under `dotnet`; `fast.dotnet-weaver-tests`
does. Re-run a failed step with a plain `just check --step <id>` before
calling it red.
