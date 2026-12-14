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

1. `main` (`editor`) enables modifiable assemblies, installs `EnvOverrides`,
   parses `Cli`, and calls `init_process_logging` (`warn`, or `info` for
   `internal editor-host`; `editor` adds `console_tracing_layer`).
2. `run_cli` dispatches. `build` and `run` read the target or host default
   (`default_native_target` for `--server` and `run`), read
   `acacia_build::EnvOverrides`, and call `cmd_build_with_options`,
   `build_project_report_outcome`, `cmd_run`, or `cmd_run_server`. `build` and
   `import` forward `--import-cache-retry`, falling back to
   `[assets] import_cache_retry`.
3. `pkg install` reads `packages.lock`, or resolves `[packages]` against
   `DEFAULT_REGISTRY_URL` and writes it, then checks out non-override entries.
   `add`, `remove`, and `update` edit `acacia.toml` and the lockfile, then
   install.
4. `--watch` re-executes the command without the flag as a child process
   group, restarting it when inputs change.

## Invariants and decisions

1. The CLI owns no build validation: `build` is only `dep:acacia-build`, with no
   direct `acacia-core` or `acacia-loader` dependency
   (`build_validation_is_owned_by_build_crate`).
2. Command features: `default` (`build`, `run`, `test`, `lighting`), `full`
   (adds `import`, `editor`). `run` and `lighting` imply `build`; `doctor`,
   `new`, `check`, `pkg`, and `internal merge-driver` build feature-free.
3. `check` and `doctor` never modify the project; `check` reports every failing
   input, including unlinked or undecodable components.
4. `--watch` counts writes after `QUIET`, ignoring hidden entries and `bin`,
   `obj`, `target`, and `caches`.
5. `pkg` preserves `acacia.toml` via `toml_edit`, omits path deps and
   overrides from `packages.lock`, and blocks `remove` of locked dependents;
   `publish` commits, tags `v<version>`, and allows only `git push` warnings.
6. `build.rs` exports `acacia_*` symbols on Linux for in-process CoreCLR
   `acacia_ffi` P/Invoke lookup and sets `$ORIGIN/../lib` RPATH beside `bin/`.

## Dependencies

- Always: `acacia-project`, `acacia-pkg`, `acacia-node`, `acacia-asset`,
  `acacia-fs` (`watch`), `acacia-process-supervisor`, `acacia-engine-identity`.
- Behind features: `acacia-build`, `acacia-run`, `acacia-import-cli`,
  `acacia-editor-cli`, `acacia-lightbake`, `acacia-test`,
  `acacia-test-runner`; `acacia-gpu-test-support` and `acacia-light3d` for
  product tests.
- No crate depends on the library; `acacia-dev-bundle` builds the install
  bundle binary and `acacia-dev-fixtures` builds the acceptance fixture.

## Features

- `build`, `run`, `test`, `lighting`, `import`, `editor` (`default`, `full`),
  plus `import-worker-fixtures` for editor CLI test fixtures.
- Engine package features (`acacia-rendering`, ...) are generated by
  `just packages sync --write` from `packages.toml`, forwarding to runtime,
  build, test, import, and `editor-package-*` crates plus `cli_feature_entries`.

## Testing

- `src/tests/` covers feature command parsing (`main`), Cargo feature
  families (`lib`), lighting errors (`bake_lighting`), and probe data sidecars
  under `acacia-rendering3d`.
- `tests/integration/` is one binary: `command_output`, `editor_sessions`
  (`editor`, Unix; `reviewed.rs` over `tests/fixtures/editor_authoring`),
  `import_workflows` (`import`, `acacia-import-gltf`, ignored), `persistence`
  (`build`, `acacia-persistence`, `scripting-rs`, ignored, over
  `tests/fixtures/persistence_state`) via `cli_support`, `project_test_process`
  (`test`, `scripting-rs`, Unix), `linux_editor_hierarchy` (Linux, `build`,
  `editor`, `acacia-ui`, `scripting-rs`, ignored, KWin Wayland over
  `tests/fixtures/c9_hierarchy_ui`), `android_export`/`ios_export`/
  `linux_export`/`web_export` (ignored) via `export_support`,
  `network_manifest`, `net_impairment_readiness`, `pkg_install`, and ignored
  `server_images` builds.
- `tests/product_harness/support.rs` (mounted as `support` by `integration`,
  `backend_conformance`, `net_impairment`, and `examples/network_workloads`)
  holds `resolve_import_worker`, `stage_import_worker_beside`, and
  `stage_import_worker_into`.
- `tests/backend_conformance.rs` and `tests/net_impairment.rs` (Linux x86_64,
  `acacia-rendering`, ignored) use `tests/product_harness/`, whose `display.rs`
  also supports `linux_editor_hierarchy`. `examples/network_workloads.rs`
  drives the network benchmark.
- Steps: `breadth.acacia-cli`, `breadth.acacia-cli.editor-sessions`,
  `fast.cli-command-output`, `fast.cli-bake-lighting`,
  `fast.cli-import-workflows`, `fast.cli-persistence`,
  `fast.test-framework-cli`, `fast.test-framework-cli-process`,
  `release.cli-{minimal,default,full}-build`, `dogfood.backend-conformance`,
  `{android,ios,linux,web}.cli-export`, `linux.editor-hierarchy`,
  `formal.reachability.benchmark-workloads`, `net.*`, and
  `acceptance.fixture-acacia-cli`.

## Entry points

- The `acacia` binary: `doctor`, `new`, `check`, `pkg` (`add`, `remove`,
  `update`, `install`, `list`, `override-path`, `new`, `publish`),
  `build` (and `build lighting`), `run`, `test` (`list`, `run`, hidden
  `build`), `import`, `editor`.
- Hidden `internal` commands: `merge-driver`, `prepare-sdk` (`build`,
  for `Acacia.Sdk`), and `editor` / `editor-host` (`acacia-editor-cli`).
