# acacia-dev-fixtures

Builds and stages the executables and artifacts that verifier steps and
tests read: fixture binaries, the import worker beside its test hosts,
and the pinned `wasm-bindgen`. It also holds the benchmark workload
examples and one counted bench.

Package: none. Zone: dev.

## Responsibilities

- Owns the fixture table: each fixture's cargo build, its build folder
  and the workspace path its consumers read.
- Publishes executables atomically and only when their bytes changed, so
  a step that reads a fixture never sees a half-written file.
- Provides the `cargo-example` workloads and the `cargo-instructions`
  bench that `benchmarks.toml` names for this package.

## Layout

| Module | Responsibility |
|---|---|
| `fixtures` | `Fixture`, `FixtureError`, the `FIXTURES` table, `FIXTURE_TARGET`, `stage_fixture`, and the staged CLI fixture's published path (`ACCEPTANCE_ACACIA_CLI`) |
| `test_artifacts` | `CargoArtifactSelector`, `ArtifactError`, `capture_cargo_artifacts` (reads cargo's JSON messages), `publish_executable`, `contained` |
| `import_artifacts` | `IMPORT_FIXTURE_WORKER`, `ImportArtifactError`; copies it beside the CoreCLR libtest hosts (`CORECLR_LIBTEST_HOSTS`) and the `acacia-build` library test host; `worker_sibling` names the copy beside a host, which `acacia-dev-check` links into a mutation build |
| `wasm_bindgen_cli` | `WasmBindgenError`; installs the `wasm-bindgen` CLI that `Cargo.lock` pins into `target/acacia-dev/wasm-bindgen`, building in `WASM_BINDGEN_BUILD` |
| `bench_games` | Shared benchmark worlds (`2d.empty`, `2d.sprites-1000`, `3d.empty`, `3d.meshes-1000`) and release web/mobile exporters (feature `benchmarks`) |
| `bench_project` | `BenchProjectError`; clean copies of sample projects for the benchmark examples |
| `examples/` | `bundle-size`, `ci-backends`, `import-project`, `cli-workloads`, `build-stages`, `web-frame`, `mobile-frame` (feature `benchmarks`) |
| `benches/` | `import_unchanged`: instruction counts of the import and the stale search over an unchanged project of 200 sources, and of the stale search over a few large ones (feature `benchmarks`) |

## Key types

- `Fixture`: a name, cargo arguments, an engine-profile scope, a
  `CargoArtifactSelector` for the one executable the build reports, and
  its `published` path. `build_args`, `build_args_for_profile` and
  `build_env` give the exact build its step runs.
- `CargoArtifactSelector`: picks executables out of cargo's artifact
  messages by target name and kind, test profile or not.

## Flow

1. A step runs `acacia-dev-fixtures fixture <name>`; `stage_fixture`
   finds the `Fixture`, builds it into `FIXTURE_TARGET` with
   `--message-format=json-render-diagnostics`, and requires exactly one
   executable inside that folder.
2. `publish_executable` hashes source and destination with SHA-256,
   returns early when they match, otherwise writes a temporary file in
   the destination folder, checks its digest, keeps the permissions,
   syncs and renames it into place.
3. `require_produced` confirms the published path.
4. `coreclr-import-fixture` and `build-import-fixture` take the staged
   worker path, locate the test hosts with a `--no-run` cargo call per
   package, and copy the worker beside each.

## Invariants and decisions

1. Every fixture builds into the one `FIXTURE_TARGET` folder; each names
   its own executable, so no fixture's build replaces another's.
2. Fixture builds turn off debug info and strip symbols (`build_env`),
   so the staged CLI binary measures a shipped-shaped binary.
3. The import worker is found only as a sibling of its host executable,
   so each CoreCLR libtest host gets its own copy, and each package's
   hosts build in their own cargo call to keep the features its verify
   recipe uses.
4. A built artifact that resolves outside its build folder is an error
   (`contained`).
5. `ACACIA_CHECK_STEP_ENV` passes the chosen steps' variables (such as
   coverage's target folder) to the host lookup builds.
6. When `ACACIA_ENGINE_PROFILE` names a narrower profile than `full`,
   `play-child` and `acacia-cli` build with `--no-default-features` and
   `acacia_engine_packages::scoped_cargo_features`; `play-child`, which
   plays a client, has `presentation` at every profile. `import-worker` keeps
   every package, because tests in many crates enable import packages
   outside their own profile through it; `target-device-runner` keeps its
   baseline build too.

## Dependencies

- `acacia-dev-support` (workspace root, exit, `require_produced`),
  `acacia-engine-packages` (`scoped_cargo_features` and engine package
  resolution), `acacia-native-libs` (ELF/Mach-O native library collection
  and staging in `cli-workloads`), `serde_json`, `sha2`, `tempfile`,
  `thiserror`, `toml`. Feature `benchmarks` adds the engine crates the
  examples use, among them `acacia-build`, `acacia-import`, `acacia-paths`,
  `acacia-shader`, `acacia-project` and `acacia-benchmark-support`. In tests,
  `acacia-process-supervisor` (`write_executable` for the fake tools they
  run) and `criterion` for the bench. For `web-frame`, `acacia-browser-test-support` and
  `acacia-web-bundle-server`.
- Dependents: `acacia-dev-catalog` (fixture paths and build folders),
  `acacia-dev-check` (`worker_sibling`), `acacia-dev-formal` (fixture build
  arguments), `acacia-dev-inspect` (builds `PLAY_CHILD` and `IMPORT_WORKER`).

## Features

- `benchmarks` builds the examples and their engine dependencies,
  including `acacia-shader/authoring` for the bundle-size shader
  library. `fast.dev-tests-fixtures` turns it on.

## Testing

- Unit tests in `src/tests/`, one folder per module; the examples
  mount their tests from `src/tests/bundle_size/`, `src/tests/ci.rs` and
  `src/tests/ci/` and are built with `test = true`.
- The tests of `bench_games`, `web-frame` and `mobile-frame` cover the
  shared worlds, manifest setup, log parsing, emulator/Simulator runner
  arguments, and fake-runner execution. Exporting and playing games on a
  browser, emulator or Simulator runs only under `just bench`.
- The bundle-size fixture tests validate the scaffold manifest, script
  attachment to a single 2D camera, and the generated Rust plugin.
- Steps: `fast.dev-tests-fixtures`. The crate is in
  `NAMED_STEP_PACKAGES`, so it has no breadth step.
- Producer steps that run the binary: `import.fixture-worker`,
  `import.build-libtest-worker`, `coreclr.fixture-import-worker`,
  `editor.play-child-fixture`, `export.fixture-target-device-runner`,
  `video.fixture-generator`, `web.fixture-wasm-bindgen` and
  `gpu.acacia-cli-fixture` (`acacia-cli`).

## Entry points

- The `acacia-dev-fixtures` binary: `fixture <name>`,
  `build-import-fixture`, `coreclr-import-fixture`, `wasm-bindgen`.
- The library modules above, for the dev crates that consume them.
- The seven examples and the bench, run by `just bench` through
  `benchmarks.toml`.
