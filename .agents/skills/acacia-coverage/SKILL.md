---
name: acacia-coverage
description: Measures Acacia's Rust and C# test coverage with just coverage - selection through the just check tiers and filters, the rust, dotnet, check, html and open actions, the 66 percent line floor, the steps a report leaves out, the files it ignores, and where reports and logs land. Use when collecting coverage, checking the floor, or reading a coverage report.
---

# Coverage

```bash
just coverage [rust|dotnet|check|html|open] [<tier>...] [--only <text>]... [--step <id>]...
```

The action defaults to `rust`. `--profile` records the run's CPU, memory
and disk use, as for `just check`. Coverage needs `jq` and
`cargo-llvm-cov`, both pinned in `.config/dev-tools.toml`.

## Selection

Coverage runs the test steps of `just check`, so it scopes by platform the
same way (`.agents/skills/acacia-check/SKILL.md`):

- No tier selects the justfile's `host-tiers`. The `cross-tiers` are always
  skipped: their steps cross-build inside the step.
- Host gates leave out the steps this machine can't run.
- `--only` and `--step` filter as in `just check`.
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

`rust` sets `CARGO_TARGET_DIR` to `target/coverage`, takes the instrumented
build's environment from `cargo llvm-cov show-env`, turns off dev-profile
debug info, and clears earlier coverage data with
`cargo llvm-cov clean --workspace` before the run. The reports are written
even when steps fail. The exit status is the run's first, then the reports'.

`dotnet` passes the collector to every `dotnet test` through MSBuild
environment properties: `VSTestCollect`, `VSTestSetting` (pointing at
`dotnet/coverlet.runsettings`, Cobertura output without test assemblies or
generated code) and `VSTestResultsDirectory`. It has no floor and no
summary.

`check` applies the floor to whatever was selected. Its verdict is the
floor's only on the default selection; for a scoped run use `rust`.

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

## Where it lands

| Path | Holds |
|---|---|
| `target/coverage` | the instrumented build and its profile data |
| `target/coverage/logs/rust`, `target/coverage/logs/dotnet` | one log per step, as for `just check` |
| `coverage/rust/lcov.info` | the lcov report |
| `coverage/rust/summary.txt` | `cargo llvm-cov report --summary-only`: one row per file, then the total |
| `coverage/rust/html` | the HTML report (`html`, `open`) |
| `coverage/dotnet` | the collector's Cobertura files |

Read the run-steps summary line of the inner `just check` before the
report: a failed step's tests count as uncovered.
