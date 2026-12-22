# acacia-cli

The `acacia` command-line tool: one clap binary whose commands parse arguments
and hand the work to the crate that owns it (build, run, import, test, editor,
packages, scaffolding).

Package: none. Zone: tooling.

## Responsibilities

- Owns the command surface: names, flags, defaults, exit codes, `--json`
  reports, `--watch` and the global `--trace-out`.
- Owns the commands no other crate holds: `check`, `doctor`, `pkg`, the
  node-file merge driver and `--watch`.
- Holds no build, run, import, test, editor or MCP logic; `acacia-build`,
  `acacia-run`, `acacia-import-cli`, `acacia-test-runner`, `acacia-lightbake`,
  `acacia-editor-cli` and `acacia-editor-mcp` do, each behind a feature.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs` | The binary: `Cli`, `Commands`, `PkgAction`, `InternalAction`, and `run_cli`, which turns each command into one call on its owning crate |
| `check`, `validate_node` | `CheckArgs`, `cmd_check` and `NodeValidator`: a project (manifest, compiled packages and `.acacia` assets), a node directory, one node file or stdin (`-`), decoding components via `acacia_build::NodeComponentValidator` (or core descriptors without `build`), or a DLC catalog against its base |
| `doctor` | `cmd_doctor`: loads the project manifest and probes `cargo`, `rustc` and `git`, and reports the pinned .NET SDK version and whether it is provisioned (not provisioned is information: the first managed build downloads it) |
| `new_project` | `cmd_new`: scaffolds through `acacia_project::scaffold::create_project` |
| `pkg` | The `acacia pkg` commands; `src/pkg/override_path.rs` prints the machine-local override file |
| `project_test` | `acacia test`: `TestAction` (`--suite cargo\|engine`) over `TestRunner`; `src/project_test/output.rs` and `src/project_test/reports.rs` write human, JSON, JSON Lines and JUnit results |
| `bake_lighting` | `BuildAction` and `cmd_bake_lighting` over `acacia-lightbake` |
| `mcp` | `McpArgs` and `cmd_mcp`: the options of `acacia_editor_mcp::serve`, from flags or the `ACACIA_EDITOR_MCP_*` variables; the HTTP tokens come from the variables only |
| `watch` | `Input`, `project_inputs` and `rerun_on_change` |
| `merge_tool` | `cmd_merge_tool`: `three_way_merge` of node files for git |
| `error`, `manifest` | `CliError`, wrapping each owning crate's error and CLI command failure variants; `manifest` re-exports `acacia_project::manifest` |

## Key types

- `Commands`: the subcommands; feature-gated variants need their feature.
- `CliError`: every command returns it; `main` prints `error: ...` and fails.
- `Input`: what a command reads: a `File` (watched through its parent
  directory, since editors save by replacing) or a `Tree`.

## Flow

1. `main` (with `editor`) enables modifiable assemblies and installs
   `EnvOverrides`, parses `Cli`, then calls `init_process_logging` (`warn`, or
   `info` for `internal editor-host`; `editor` adds `console_tracing_layer`).
2. `run_cli` dispatches. `build` and `run` read the target or fall back to the
   host (`default_native_target` for `--role server` and `run`), read
   `acacia_build::EnvOverrides` from the environment, and call
   `cmd_build_with_options`, `build_project_report_outcome`, `cmd_run` or
   `cmd_run_server`. `build` and `import` pass `--import-cache-retry` on;
   without it the project's `[assets] import_cache_retry` decides. `clean`
   parses its role, target and profile alike and calls
   `acacia_build::clean_products`.
3. `pkg install` reads `packages.lock`, or resolves `[packages]` against
   `DEFAULT_REGISTRY_URL` and writes it, then checks out each entry not under a
   local override. `add`, `remove` and `update` edit `acacia.toml` and the
   lockfile, then install.

## Invariants and decisions

1. The CLI owns no build validation: the `build` feature is only
   `dep:acacia-build`, and the manifest has no direct `acacia-core` or
   `acacia-loader` dependency (`build_validation_is_owned_by_build_crate`).
2. `check` and `doctor` never modify the project. `check` reports every failing
   input, including unlinked or undecodable component data.
3. `--watch` re-executes its command line without the flag as a child in its
   own process group, restarting it when an input changes. It counts only
   writes, waits for files to hold still for `QUIET`, and ignores hidden
   entries and `bin`, `obj`, `target` and `caches`, which a build writes
   itself.
4. `pkg` keeps `acacia.toml` formatting through `toml_edit`. Path dependencies
   and overrides are never written to `packages.lock`. `remove` refuses a
   package another lockfile entry depends on. `publish` commits, tags
   `v<version>`, pushes; only the push may fail, with a warning.
5. `build.rs` exports the binary's `acacia_*` symbols on Linux, so CoreCLR
   started in-process by the editor's headless play backend finds its
   `acacia_ffi` P/Invoke entry points in the main program, and links
   `$ORIGIN/../lib` as the binary's run path on Linux so a bundle finds its
   shared libraries beside `bin/`.

## Dependencies

- Always: `acacia-project` (manifest, scaffold), `acacia-pkg`, `acacia-node`
  (parse and merge), `acacia-asset`, `acacia-fs` (`watch`), `acacia-paths` (the
  generated folders `run --watch` ignores), `acacia-process-supervisor`
  (tracing, captured runs, `ProcessContainment`), `acacia-engine-identity`
  (`--version`), `acacia-scripting-build` (the pinned .NET SDK lookup in
  `doctor`).
- Behind features: `acacia-build`, `acacia-run`, `acacia-import-cli`,
  `acacia-editor-cli`, `acacia-editor-mcp`, `acacia-lightbake`, `acacia-test`,
  `acacia-test-runner`; `acacia-gpu-test-support`, `acacia-light3d` for tests.
- No crate depends on the library. `acacia-dev-bundle` builds the binary for
  the install bundle and `acacia-dev-fixtures` as the GPU test CLI fixture;
  `acacia-editor-cli` spawns `internal editor-host`.

## Features

- `build`, `run`, `test`, `lighting`, `import`, `editor`: the command families.
  `default` holds `build`, `run`, `test` and `lighting`; `full` adds `import`
  and `editor`; `run` and `lighting` imply `build`. `doctor`, `new`, `check`,
  `pkg` and `internal merge-driver` need none.
- `import-worker-fixtures`: turns on `editor` and its import worker fixtures.
- The engine package features (`acacia-rendering`, `acacia-physics3d`, ...) are
  generated by `just packages sync --write` from
  `crates/acacia-engine-packages/catalog/packages.toml`. Each forwards the
  package to `acacia-build`, `acacia-run`, `acacia-test-runner`,
  `acacia-import-cli` and the editor CLI's `editor-package-*` feature, and adds
  the package's `cli_feature_entries`: `acacia-agent` brings `acacia mcp`.

## Testing

- `src/tests/`: command parsing by feature (`main`), Cargo feature families
  (`lib`), lighting errors and probe data (`bake_lighting`), `mcp` options.
- `tests/integration/` is one binary: `command_output` (help, version, check,
  doctor, trace, watch), `build_requests` (invalid build/host rejection),
  `editor_sessions` (`reviewed.rs` drives `tests/fixtures/editor_authoring`,
  `agent_tasks.rs` drives a session through `acacia mcp`), `mcp` (stdio, HTTP,
  tokens, TLS, logging), `managed_sdk` (C# package SDK pin), `pkg_install`,
  `project_test_process`, `network_manifest`, `net_impairment_readiness`.
  Ignored, run by step: `import_workflows`, `persistence` via `cli_support`,
  `managed_sdk::rust_inert`, `linux_editor_hierarchy` (virtual KWin Wayland +
  EIS), `android_export`, `ios_export`, `linux_export`, `web_export` via
  `export_support` (also the web entry with a blank, a missing and a non-canvas
  id, and a corrupt startup world), `nostd_export`, `server_images`.
- `tests/backend_conformance.rs` and `tests/net_impairment.rs` (Linux x86_64,
  `acacia-rendering`, ignored) launch products through
  `tests/product_harness/`: `display.rs` also serves `linux_editor_hierarchy`,
  `support.rs` stages the import worker beside `acacia` for every suite.
  `examples/network_workloads.rs` drives the network benchmark.
- Steps: `breadth.acacia-cli`, `breadth.acacia-cli.editor-sessions`,
  `fast.cli-command-output`, `fast.cli-bake-lighting`,
  `fast.cli-import-workflows`, `fast.cli-managed-sdk`, `fast.cli-persistence`,
  `fast.test-framework-cli`, `fast.test-framework-cli-process`,
  `release.cli-minimal-build`, `release.cli-default-build`,
  `release.cli-full-build`, `isolation.cli-nostd-export`, `web.cli-export`,
  `dogfood.backend-conformance`, `android.cli-export`, `ios.cli-export`,
  `android.cli-export-device`, `linux.cli-export`, `linux.editor-hierarchy`,
  `formal.reachability.benchmark-workloads`, `net.server-base-images`,
  `net.image-publish`, `net.server-images`, `net.kubernetes`, `net.impairment`,
  `gpu.acacia-cli-fixture`.

## Entry points

- The `acacia` binary: `doctor`, `new`, `check`, `pkg` (`add`, `remove`,
  `update`, `install`, `list`, `override-path`, `new`, `publish`), `build` (and
  `build lighting`), `clean`, `run`, `test` (`list`, `run`, hidden `build`),
  `import`, `editor`, `mcp`.
- Hidden `internal` commands: `merge-driver`, `prepare-sdk` (`build`, for
  `Acacia.Sdk`), `editor` and `editor-host` (`acacia-editor-cli`).
