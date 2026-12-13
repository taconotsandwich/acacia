# acacia-dev-fixtures

Builds and stages the executables and artifacts that verifier steps and
tests read: fixture binaries, the import worker beside its test hosts,
the target-runtime probe packages and the pinned `wasm-bindgen`. It also
holds the benchmark workload examples.

Package: none. Zone: dev.

## Responsibilities

- Owns the fixture table: each fixture's cargo build, its build folder
  and the workspace path its consumers read.
- Publishes executables atomically and only when their bytes changed, so
  a step that reads a fixture never sees a half-written file.
- Provides the `cargo-example` workloads that `benchmarks.toml` names
  for this package.

## Layout

| Module | Responsibility |
|---|---|
| `fixtures` | `Fixture`, the `FIXTURES` table, `FIXTURE_TARGET`, `stage_fixture`, and the acceptance fixtures' published paths (`ACCEPTANCE_ACACIA_CLI`, `ACCEPTANCE_EDITOR_UI_DRIVER`, `ACCEPTANCE_TEST_WORKER`) |
| `test_artifacts` | `CargoArtifactSelector`, `capture_cargo_artifacts` (reads cargo's JSON messages), `publish_executable`, `contained` |
| `import_artifacts` | `IMPORT_FIXTURE_WORKER`; copies it beside the CoreCLR libtest hosts (`CORECLR_LIBTEST_HOSTS`) and the `acacia-build` library test host; `worker_sibling` names the copy beside a host, which `acacia-dev-check` links into a mutation build |
| `wasm_bindgen_cli` | Installs the `wasm-bindgen` CLI that `Cargo.lock` pins into `target/acacia-dev/wasm-bindgen`, building in `WASM_BINDGEN_BUILD` |
| `target_device_artifacts` | `TargetRuntimeProbe`: packages `crates/acacia-acceptance/tests/fixtures/target_runtime_probe` for Android or the iOS simulator with the staged CLI |
| `bench_project` | Clean copies of `samples/sample-core` for the benchmark examples |
| `examples/` | `bundle-size`, `ci-backends`, `import-project`, `cli-workloads`, `build-stages` (feature `benchmarks`) |

## Key types

- `Fixture`: a name, cargo arguments, an engine-profile scope, a
  `CargoArtifactSelector` for the one executable the build reports, and
  its `published` path. `build_args`, `build_args_for_profile` and
  `build_env` give the exact build its step runs.
- `CargoArtifactSelector`: picks executables out of cargo's artifact
  messages by target name and kind, test profile or not.
- `TargetRuntimeProbe`: `Android` or `Ios`, with the package and the
  executable path the target-device runner launches.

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
5. `acceptance-target-runtime-probe` copies the probe fixture into the
   target folder, rewrites its path dependencies, stages the CLI and import
   worker together, runs `acacia test build` and publishes the package
   and executable.

## Invariants and decisions

1. Every fixture builds into the one `FIXTURE_TARGET` folder; each names
   its own executable, so no fixture's build replaces another's.
2. Fixture builds turn off debug info and strip symbols (`build_env`),
   so the acceptance size cap measures a shipped-shaped binary.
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
   `acacia_engine_packages::scoped_cargo_features`. `import-worker` keeps
   every package, because tests in many crates enable import packages
   outside their own profile through it; acceptance-only fixtures
   (`controlled-play-child`, `editor-ui-driver`, `test-worker`,
   `target-device-runner`) keep their baseline builds too.

## Dependencies

- `acacia-dev-support` (workspace root, exit, `require_produced`),
  `acacia-engine-packages` (`scoped_cargo_features` and engine package
  resolution), `acacia-native-libs` (ELF/Mach-O native library collection
  and staging in `cli-workloads`), `acacia-validation` (`PROBE_BUNDLE_ID`),
  `serde_json`, `sha2`, `tempfile`, `toml`. Feature `benchmarks` adds the
  engine crates the examples use, among them `acacia-build`,
  `acacia-import`, `acacia-paths`, `acacia-shader`, `acacia-project` and
  `acacia-benchmark-support`.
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
- The bundle-size fixture tests validate the scaffold manifest, script
  attachment to a single 2D camera, and the generated Rust plugin.
- Steps: `fast.dev-tests-fixtures`. The crate is in
  `NAMED_STEP_PACKAGES`, so it has no breadth step.
- Producer steps that run the binary: `import.fixture-worker`,
  `import.build-libtest-worker`, `coreclr.fixture-import-worker`,
  `editor.play-child-fixture`, `video.fixture-generator` and
  `web.fixture-wasm-bindgen`. No step
  stages `controlled-play-child`, `acacia-cli`, `editor-ui-driver`,
  `test-worker` or `target-device-runner`, or runs
  `acceptance-target-runtime-probe`: they serve acacia-acceptance, which
  is outside the verifier.

## Entry points

- The `acacia-dev-fixtures` binary: `fixture <name>`,
  `build-import-fixture`, `coreclr-import-fixture`,
  `wasm-bindgen`, `acceptance-target-runtime-probe`.
- The library modules above, for the dev crates that consume them.
- The five examples, run by `just bench` through `benchmarks.toml`.
