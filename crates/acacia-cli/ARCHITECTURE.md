# acacia-cli

The `acacia` command-line tool: one clap binary whose commands parse
arguments and hand the work to the crate that owns it (build, run, import,
test, editor, packages, scaffolding).

Package: none. Zone: tooling.

## Responsibilities

- Owns the command surface: names, flags, defaults, exit codes, `--json`
  reports, `--watch` and the global `--trace-out`.
- Owns the commands no other crate holds: `check`, `doctor`, `pkg` (over
  `acacia-pkg`), the node-file merge driver and `--watch`.
- Holds no build, run, import, test or editor logic; those come from
  `acacia-build`, `acacia-run`, `acacia-import-cli`, `acacia-test-runner`,
  `acacia-lightbake` and `acacia-editor-cli`, each behind a feature.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs` | The binary: `Cli`, `Commands`, `PkgAction`, `InternalAction`, and `run_cli`, which turns each command into one call on its owning crate |
| `check`, `validate_node` | `CheckArgs`, `cmd_check` and `NodeValidator`: a project (manifest, compiled packages and `.acacia` assets), a node directory, one node file or stdin (`-`), decoding components via `acacia_build::NodeComponentValidator` (or core descriptors without `build`), or a DLC catalog against its base |
| `doctor` | `cmd_doctor`: loads the project manifest and probes `cargo`, `rustc`, `dotnet` and `git` |
| `new_project` | `cmd_new`: scaffolds through `acacia_project::scaffold::create_project` |
| `pkg` | The `acacia pkg` commands; `src/pkg/override_path.rs` prints the machine-local override file |
| `project_test` | `acacia test`: `TestAction` (`--suite cargo\|engine`) over `TestRunner`; `src/project_test/output.rs` and `src/project_test/reports.rs` write human, JSON, JSON Lines and JUnit results |
| `bake_lighting` | `BuildAction` and `cmd_bake_lighting` over `acacia-lightbake` |
| `watch` | `Input`, `project_inputs` and `rerun_on_change` |
| `merge_tool` | `cmd_merge_tool`: `three_way_merge` of node files for git |
| `error`, `manifest` | `CliError`, which wraps each owning crate's error; `manifest` re-exports `acacia_project::manifest` |

## Key types

- `Commands`: the top-level subcommands; feature-gated variants exist
  only when their feature is on, so a minimal build parses fewer
  commands rather than failing at run time.
- `CliError`: every command returns it; `main` prints `error: ...` and
  exits with failure.
- `Input`: what a command reads, a `File` (watched through its parent
  directory, since editors save by replacing) or a `Tree`.

## Flow

1. `main` (with `editor`) enables modifiable assemblies and installs
   `EnvOverrides`, parses `Cli`, then calls `init_process_logging` (`warn`,
   or `info` for `internal editor-host`; `editor` adds `console_tracing_layer`).
2. `run_cli` dispatches. `build` and `run` read the target or fall back
   to the host (`default_native_target` for `--server` and `run`), read
   `acacia_build::EnvOverrides` from the environment, and call
   `cmd_build_with_options`, `build_project_report_outcome`, `cmd_run` or
   `cmd_run_server`. `build` and `import` pass `--import-cache-retry` on;
   without it the project's `[assets] import_cache_retry` decides.
3. `pkg install` reads `packages.lock`, or resolves `[packages]` against
   `DEFAULT_REGISTRY_URL` and writes it, then checks out each entry not
   under a local override. `add`, `remove` and `update` edit `acacia.toml`
   and the lockfile, then install.
4. A `--watch` run re-executes the same command line without the flag as
   a child in its own process group, stops it when an input changes, and
   starts it again.

## Invariants and decisions

1. The CLI owns no build validation: the `build` feature is only
   `dep:acacia-build`, and the manifest has no direct `acacia-core` or
   `acacia-loader` dependency (`build_validation_is_owned_by_build_crate`).
2. The command families are features: `default` holds `build`, `run`,
   `test` and `lighting`, `full` adds `import` and `editor`. `run` and
   `lighting` imply `build`. `doctor`, `new`, `check`, `pkg` and
   `internal merge-driver` build with no features.
3. `check` and `doctor` never modify the project. `check` reports every
   failing input, including unlinked or undecodable component data.
4. `--watch` counts only writes, waits for files to hold still for
   `QUIET`, and ignores hidden entries and `bin`, `obj`, `target` and
   `caches`, which a build writes itself.
5. `pkg` keeps `acacia.toml` formatting through `toml_edit`. Path
   dependencies and overrides are never written to `packages.lock`.
   `remove` refuses a package another lockfile entry depends on.
   `publish` commits, tags `v<version>` and pushes; only the push may fail
   with a warning.
6. `build.rs` exports the binary's `acacia_*` symbols on Linux, so
   CoreCLR started in-process by the editor's headless play backend finds
   its `acacia_ffi` P/Invoke entry points in the main program, and links
   `$ORIGIN/../lib` as the binary's run path on Linux so a bundle finds
   its shared libraries beside `bin/`.

## Dependencies

- Always: `acacia-project` (manifest, scaffold), `acacia-pkg`,
  `acacia-node` (parse and merge), `acacia-asset`, `acacia-fs` (`watch`),
  `acacia-process-supervisor` (tracing, captured runs, `ProcessContainment`),
  `acacia-engine-identity` (`--version`).
- Behind features: `acacia-build`, `acacia-run`, `acacia-import-cli`,
  `acacia-editor-cli`, `acacia-lightbake`, `acacia-test`,
  `acacia-test-runner`; `acacia-gpu-test-support` and `acacia-light3d`
  for product tests.
- No crate depends on the library. `acacia-dev-bundle` builds the binary
  for the install bundle and `acacia-dev-fixtures` builds it as the
  acceptance fixture; `acacia-editor-cli` spawns `internal editor-host`.

## Features

- `build`, `run`, `test`, `lighting`, `import`, `editor`: the command
  families above; `default` and `full` group them.
- `import-worker-fixtures` turns on `editor` and the editor CLI's import
  worker fixtures for tests.
- The engine package features (`acacia-rendering`, `acacia-physics3d`,
  ...) are generated by `just packages sync --write` from
  `crates/acacia-engine-packages/catalog/packages.toml`. Each forwards
  the package to `acacia-build`, `acacia-run`, `acacia-test-runner`,
  `acacia-import-cli` and the editor CLI's `editor-package-*` feature,
  and adds the package's `cli_feature_entries`.

## Testing

- `src/tests/` covers command parsing by feature (`main`), Cargo feature
  families (`lib`), and lighting errors (`bake_lighting`). With
  `acacia-rendering3d`, it checks that probe data is written beside a scene.
- `tests/integration/` is one binary: `command_output` runs the built
  binary (help, version, check, doctor, trace, watch), `editor_sessions`
  (`editor`, Unix; `editor_sessions/reviewed.rs` drives
  `tests/fixtures/editor_authoring`), `import_workflows` (`import` and
  `acacia-import-gltf`, ignored), `persistence` (`build`,
  `acacia-persistence` and `scripting-rs`, ignored, driving a server from
  `tests/fixtures/persistence_state`) via `cli_support`,
  `project_test_process` (`test` and `scripting-rs`, Unix),
  `linux_editor_hierarchy` (Linux, `build`, `editor`, `acacia-ui` and
  `scripting-rs`, ignored; the windowed editor's hierarchy panel under
  virtual KWin Wayland over `tests/fixtures/c9_hierarchy_ui`),
  `android_export` (`build`, ignored), `ios_export` (`build`, ignored),
  `linux_export` (Linux, `build` and `acacia-rendering`, ignored) and
  `web_export` (`build`, ignored) via `export_support`, `network_manifest`,
  `net_impairment_readiness`, `pkg_install` (`pkg install` diamond and cycle
  resolution), and the ignored `server_images` builds.
- `tests/backend_conformance.rs` and `tests/net_impairment.rs` (Linux
  x86_64, `acacia-rendering`, ignored) launch products from
  `tests/fixtures/backend-conformance` via `tests/product_harness/`, whose
  `display.rs` also holds the D-Bus, KWin and EIS pointer helpers
  `linux_editor_hierarchy` uses.
  `examples/network_workloads.rs` drives the network benchmark.
- Steps: `breadth.acacia-cli`, `breadth.acacia-cli.editor-sessions`,
  `fast.cli-command-output`, `fast.cli-bake-lighting`,
  `fast.cli-import-workflows`, `fast.cli-persistence`,
  `fast.test-framework-cli`, `fast.test-framework-cli-process`,
  `release.cli-minimal-build`, `release.cli-default-build`,
  `release.cli-full-build`, `dogfood.backend-conformance`,
  `android.cli-export`, `android.cli-export-device`, `ios.cli-export`,
  `linux.cli-export`, `linux.editor-hierarchy`, `web.cli-export`,
  `formal.reachability.benchmark-workloads`, `net.server-base-images`,
  `net.image-publish`, `net.server-images`, `net.kubernetes`,
  `net.impairment`, `acceptance.fixture-acacia-cli`.

## Entry points

- The `acacia` binary: `doctor`, `new`, `check`, `pkg` (`add`, `remove`,
  `update`, `install`, `list`, `override-path`, `new`, `publish`),
  `build` (and `build lighting`), `run`, `test` (`list`, `run`, hidden
  `build`), `import`, `editor`.
- Hidden `internal` commands: `merge-driver`, `prepare-sdk` (`build`,
  for `Acacia.Sdk`), and `editor` / `editor-host` (`acacia-editor-cli`).
