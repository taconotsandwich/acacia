# acacia-acceptance

The Gherkin acceptance harness and cross-package integration tests.

Package: none. Zone: dev.

## Responsibilities

- Owns `tests/features`, scenario tags/steps, isolated fixtures, host
  capability probes, and scenario adapters/drivers.
- Runs `ExecutionTarget` scenarios selected by environment variables through
  adapters (runtime, CLI, cargo, import, editor, GPU, loopback, .NET, platform
  builds), oracles, and direct assertion drivers.
- Hosts cross-package integration tests, GPU frame and sprite benchmarks.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `AcceptanceWorld`, the default feature, fixture and sample paths |
| `host_probe` | `load_features`, `parse_feature_metadata`, `ScenarioMetadata`, `AcceptanceEnvironment`, `AutomationMode`, `PlatformTarget`, `ExecutionTarget`, `ScenarioId`, `ScenarioExecutionId`, tag parsing, host capability probes, and `CapabilityExecutionPlan` |
| `fixture` | `resolve_scenario_fixtures`, `FixtureIdentity`, `FixtureSourceKind`, `FixtureWorkspace` and isolated fixture workspaces |
| `scenario` | `ScenarioPlan`, `ScenarioScope`, the adapters (`src/scenario/adapters/`), oracles, child-process registry and containment, and one driver per scenario family |
| `bounded_file`, `bounded_wasm`, `executable_artifact`, `dotnet_tooling` | Bounded no-follow reads, core wasm preflight, local content digests, captured tool executables, the .NET tooling the gate runs against |
| `linked_packages` | `LINKED_PACKAGES` and the package editors registered with the editor registry, generated from the package catalog |
| `build.rs` | Retains the cargo and rustc paths and identities, host target, cargo home and target root; exports the `acacia_*` symbols on Linux and Windows |

Test-side files: `tests/acceptance.rs` with `tests/acceptance/` and
`tests/steps/` (the runner and step definitions), `tests/features/`,
`tests/fixtures/`, `tests/integration/`, `tests/tween_camera_allocations.rs`
and `benches/`.

## Key types

- `AcceptanceWorld`: the cucumber world of one scenario: its
  `ScenarioScope` (plan, fixture, adapters, child processes), the world
  document and its read-back snapshot, the frame and the scenario drivers.
- `ScenarioMetadata`: a scenario's execution identity, outline cases,
  automation, clock and randomness control, environment, platform target,
  adapters and capabilities.
- `ExecutionTarget` and `CapabilityExecutionPlan`: execution environment
  filter and preflighted host capability decisions per scenario.

## Flow

1. The `acceptance` runner verifies rejection controls and resolves the
   `ExecutionTarget` named by `ACACIA_ACCEPTANCE_AUTOMATION`,
   `ACACIA_ACCEPTANCE_ENVIRONMENT` and `ACACIA_ACCEPTANCE_TARGET`.
2. It loads and expands `.feature` files, parses `ScenarioMetadata`, probes
   host capabilities, builds `CapabilityExecutionPlan`, and resolves fixture
   identities.
3. It filters scenarios matching the target whose required capabilities are
   available, installing `ScenarioPlan` before each scenario and tearing down
   `ScenarioScope` after.
4. Each `Then` driver asserts its expectations directly; the process exits
   non-zero if any step failed, skipped, or failed teardown.

## Invariants and decisions

1. Scenarios run one at a time on one thread through
   `futures::executor::block_on`, because the world owns a runtime play
   backend that is not `Send`.
2. The library builds only with `harness`, so a test that spans two
   packages links neither the harness nor the packages it drives.
3. A platform build runs the executables its toolchain probe retained,
   identity-checked before each child. The Web toolchain needs the `clang`
   first on PATH, which its lease hands cc-rs as `CC_wasm32_unknown_unknown`.
4. A role executable (`RequiredExecutableArtifact`) is read under
   `MAX_SHIPPED_EXECUTABLE_BYTES` and staged into a `Bundle::prefix` layout
   (`bin/` and `lib/` via `native_libs_dir`, staging shared libraries with
   `acacia-native-libs`); a toolchain program (`ExecutableFileIdentity`) is
   read under `MAX_TOOLCHAIN_EXECUTABLE_BYTES`. On Unix,
   `PreparedHostDestination` writes staged executables in a child process so
   concurrent forks never inherit a writable descriptor.

## Dependencies

- `acacia-validation` (`target_runtime` protocol and digests),
  `acacia-process-supervisor` (containment), `acacia-editor-protocol` and
  the package editors, `acacia-script-rs`, `acacia-script-cs`,
  `acacia-acceptance-native-script-probe`; with `harness`, `acacia-build`
  and `acacia-import-cli`; with `facade`, `acacia`; the engine package
  crates behind their package features; `cucumber`, `futures`, `wasmparser`,
  `acacia-native-libs`, `goblin` in tests.
- Dependents: none.

## Features

- `harness`: the library and the `acceptance` runner, with the packages the
  scenarios link.
- `facade`: the `acacia` facade for tests that install packages through
  it, with authoring builds of the packages it serializes.
- `default`: `harness`, `facade` and the engine package features, whose
  entries `just packages sync --write` generates.
- `gpu-timings`: the `render_pass_costs` and `particle_draw_prep` benchmarks.
- `import-worker-fixtures`, `shell-overlays`, `shell-panels`,
  `world-view-tests` and its per-package variants, `project-tests`,
  `package-parity`, `inspection-test-support`: gate integration modules
  that drive a live editor host, package editors or projects.

## Testing

- `src/tests/`: bounded reads and wasm, host probes, executable artifacts,
  fixtures, and scenario adapters, oracles, and drivers.
- `tests/integration/`: cross-package integration modules.
  Behavior editor fixtures use the schema declared by `acacia-behavior`.
- No verifier step builds or runs the crate or
  `acacia-acceptance-native-script-probe`: both are in acacia-dev-catalog's
  `EXCLUDED_PACKAGES` until the suite's redesign is decided.
- `just bench` builds the `render_pass_costs`, `particle_draw_prep` and
  `sprite_prep` benchmarks that `benchmarks.toml` names. The explicit
  `render_pass_costs` target path lets dependency scanning see the scene
  helpers, including the `acacia-cloth` deformation fixture.

## Entry points

- The `acceptance` test target, a custom cucumber main.
- Library: `AcceptanceWorld`, `host_probe` metadata/probe/planning APIs,
  fixture resolution, and `ScenarioScope`.
