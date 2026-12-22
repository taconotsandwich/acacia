# acacia-cli

The `acacia` command-line tool: one clap binary whose commands parse arguments
and hand the work to the crate that owns it (build, run, import, test, editor,
packages, scaffolding).

Package: none. Zone: tooling.

## Responsibilities

- Owns the command surface: names, flags, defaults, exit codes, `--json`
  reports, `--watch`, the global `--trace-out` and the hidden `--worker-job`.
- Owns the commands no other crate holds: `check`, `doctor`, `pkg`, the
  node-file merge driver and `--watch`; serves the `Acacia.Project` routes
  `check`, `doctor`, `build`, `clean`, `run`, `test`, `pkg`, `import`, `lighting
  bake` and, with `editor`, `scripts build` are the short forms of, and the
  engine package routes, which have no command.
- Holds no build, run, import, test, editor or MCP logic; `acacia-build`,
  `acacia-run`, `acacia-import-cli`, `acacia-test-runner`, `acacia-lightbake`,
  `acacia-editor-cli` and `acacia-editor-mcp` do, each behind a feature.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs` | The binary: `Cli`, `Commands`, `PkgAction`, `InternalAction`, and `run_cli`, which turns each command into one call on its owning crate |
| `routes` | `ROUTES`, one entry per route served here with its handler; `run` and `run_in_foreground`, which run one and keep its job record in the project; `work_for` and `run_for_parent` make the process a worker, which ends the record of the job an editor made and is cancelled when its stdin ends |
| `check`, `validate_node` | The check route, `CheckArgs`, `cmd_check` and `NodeValidator`: a project (manifest, compiled packages and `.acacia` assets), a node directory, one node file or stdin (`-`), decoding components via `acacia_build::NodeComponentValidator` (or core descriptors without `build`), or a DLC catalog against its base |
| `doctor` | The doctor route and `cmd_doctor`: loads the project manifest and probes `cargo`, `rustc` and `git`, and reports the pinned .NET SDK version and whether it is provisioned (not provisioned is information: the first managed build downloads it) |
| `build`, `run` | The build, clean and run routes with `BuildArguments`, `CleanArguments`, `RunArguments` and their verbs, over `acacia-build` and `acacia-run`; `default_native_target` |
| `new_project` | `cmd_new`: creates through `acacia_launcher::project::create_project`, so the project joins the launcher's list |
| `pkg` | The Packages routes and the `acacia pkg` commands that are their short forms (`src/pkg/route.rs`: arguments, handlers, verbs); `PackageEntry`, one package of `packages.lock`; `src/pkg/override_path.rs` finds the machine-local override file; `engine_packages` serves the engine package list and set enabled routes |
| `project_test` | `acacia test`: `TestAction` (`--suite cargo\|engine`) over `TestRunner`; the test list and test run routes, with `TestArguments` (`src/project_test/arguments.rs`) shared by both and built from the flags; `src/project_test/output.rs` and `src/project_test/reports.rs` write human, JSON, JSON Lines and JUnit results; hidden `test build` is the editor's image build and no route |
| `import` | The import route (`ImportArguments`, `cmd_import`) over `acacia-import-cli`: every asset, the named `paths` or a model `source` to stage; `target`, `role`, `source`, `publishBaseline` and `importCacheRetry` are the command line's alone |
| `bake_lighting` | `BuildAction`, the lighting bake route (`BakeArguments`, its `scene` the command line's alone) and `cmd_bake_lighting` over `acacia-lightbake` |
| `scripts` | With `editor`, the script build route over `acacia_editor_cli::scripts`; stages go to stderr |
| `mcp` | `McpArgs` and `cmd_mcp`: the options of `acacia_editor_mcp::serve`, from flags or the `ACACIA_EDITOR_MCP_*` variables; the HTTP tokens come from the variables only |
| `watch` | `Input`, `project_inputs` and `rerun_on_change` |
| `merge_tool` | `cmd_merge_tool`: `three_way_merge` of node files for git |
| `error`, `manifest` | `CliError`, wrapping each owning crate's error and CLI command failure variants; `manifest` re-exports `acacia_project::manifest` |

## Key types

- `Commands`: the subcommands; feature-gated variants need their feature.
- `CliError`: every command returns it; `main` prints `error: ...` and exits
  with its `exit_code`: 130 for cancelled work, 1 for any other failure.
- `RouteCall`, `RouteReport`, `RouteReply`: a handler's input, outcome and job.

## Flow

1. `main` (with `editor`) enables modifiable assemblies and installs
   `EnvOverrides`, parses `Cli`, then calls `init_process_logging` (`warn`, or
   `info` for `internal editor-host`; `editor` adds `console_tracing_layer`).
2. `run_cli` dispatches. Build and run fall back to the host's target; without
   `--import-cache-retry`, `build` and `import` follow the project's setting.
3. `pkg install` reads `packages.lock`, or resolves `[packages]` against
   `DEFAULT_REGISTRY_URL` and writes it, then checks out each entry not under a
   local override. `add`, `remove` and `update` edit both files, then install.
   `new` and `publish` act on a package folder and leave no job record.
4. A route's verb passes its options as arguments to
   `routes::run_in_foreground`: it checks them against the `RouteSpec`, writes
   a running `Job`, calls the handler, writes the outcome (an oversized result
   as an artifact) and hands the value back to print.

## Invariants and decisions

1. The CLI owns no build validation: `build` is only `dep:acacia-build`, and
   the manifest names neither `acacia-core` nor `acacia-loader`.
2. `check` and `doctor` write nothing but job records, only under a project's
   `.acacia/editor/jobs`. `check` reports every failing input.
3. `--watch` re-executes its command line without the flag as a child in its
   own process group, restarting it when an input changes. It counts only
   writes, waits for `QUIET`, and ignores hidden entries and the `bin`, `obj`,
   `target` and `caches` a build writes.
4. `pkg` keeps `acacia.toml` formatting through `toml_edit`. Path dependencies
   and overrides never reach `packages.lock`. `remove` refuses a package another
   entry depends on. `publish` commits, tags `v<version>` and pushes; only the
   push may fail, with a warning.
5. On Linux `build.rs` exports the binary's `acacia_*` symbols, where CoreCLR
   finds its `acacia_ffi` entry points, and sets the run path `$ORIGIN/../lib`.
6. A job's `value` is the `--json` report (the `--format json` output of `test`,
   a bake's files written and warnings). The first Ctrl-C cancels the route's
   work, whose job ends `Cancelled`; the second ends the process. A cancelled
   build that leaves processes behind ends `Failed`. A cancelled test run keeps
   its report. Package commands heed the flag between steps.
7. A test route prints as it works only in the `format` a command line names
   (`Command line only.`). `test build` shares the process's one Ctrl-C flag.

## Dependencies

- Always: `acacia-editor-protocol` (route specs, the job store),
  `acacia-launcher` (`new`), `acacia-project` (manifest, templates),
  `acacia-pkg`, `acacia-node` (parse and merge), `acacia-asset`, `acacia-fs`
  (`watch`), `acacia-paths` (the generated folders `run --watch` ignores),
  `acacia-process-supervisor` (tracing, captured runs), `acacia-engine-identity`
  (`--version`), `acacia-scripting-build` (the .NET SDK lookup).
- Behind features: `acacia-build`, `acacia-run`, `acacia-import-cli`,
  `acacia-editor-cli`, `acacia-editor-mcp`, `acacia-lightbake`, `acacia-test`,
  `acacia-test-runner`; `acacia-gpu-test-support`, `acacia-light3d` for tests.
- No crate depends on the library. `acacia-dev-bundle` and
  `acacia-dev-fixtures` build the binary; `acacia-editor-cli` spawns its
  `internal editor-host`.

## Features

- `build`, `run`, `test`, `lighting`, `import`, `editor`: the command families.
  `default` holds the first four; `full` adds `import` and `editor`; `run` and
  `lighting` imply `build`. The other commands need none.
- `import-worker-fixtures`: turns on `editor` and its import worker fixtures.
- The engine package features (`acacia-rendering`, `acacia-physics3d`, ...) are
  generated by `just packages sync --write` from
  `crates/acacia-engine-packages/catalog/packages.toml`. Each forwards the
  package to `acacia-build`, `acacia-run`, `acacia-test-runner`,
  `acacia-import-cli` and the editor CLI's `editor-package-*` feature, and adds
  the package's `cli_feature_entries`: `acacia-agent` brings `acacia mcp`.

## Testing

- `src/tests/`: command parsing, feature families (`lib`), the route table and
  its job records (`routes`), `build`, `bake_lighting`, `mcp`.
- `tests/integration/` is one binary: `command_output` (help, version, the
  routes' verbs and job records, Ctrl-C, trace, watch), `build_requests` (invalid
  build/host rejection), `editor_sessions` (`reviewed.rs` drives
  `tests/fixtures/editor_authoring`, `agent_tasks.rs` drives a session through
  `acacia mcp`), `mcp` (stdio, HTTP, tokens, TLS, logging), `managed_sdk` (C#
  package SDK pin), `pkg_install`, `project_test_process`, `network_manifest`,
  `net_impairment_readiness`. Ignored, run by step: `import_workflows`,
  `persistence` via `cli_support`, `managed_sdk::rust_inert`,
  `linux_editor_hierarchy` (virtual KWin Wayland + EIS), `android_export`,
  `ios_export`, `linux_export`, `web_export` via `export_support`,
  `nostd_export`, `server_images`.
- `tests/backend_conformance.rs` and `tests/net_impairment.rs` (ignored) launch
  products through `tests/product_harness/`; `examples/network_workloads.rs`
  drives the network benchmark.
- Steps: `breadth.acacia-cli`, `breadth.acacia-cli.editor-sessions`, `fast.cli-command-output`,
  `fast.cli-bake-lighting`, `fast.cli-import-workflows`, `fast.cli-managed-sdk`, `fast.cli-persistence`,
  `fast.test-framework-cli`, `fast.test-framework-cli-process`, `release.cli-minimal-build`,
  `release.cli-default-build`, `release.cli-full-build`, `isolation.cli-nostd-export`, `web.cli-export`,
  `dogfood.backend-conformance`, `android.cli-export`, `ios.cli-export`, `android.cli-export-device`,
  `linux.cli-export`, `linux.editor-hierarchy`, `formal.reachability.benchmark-workloads`, `net.server-base-images`,
  `net.image-publish`, `net.server-images`, `net.kubernetes`, `net.impairment`, `gpu.acacia-cli-fixture`.

## Entry points

- The `acacia` binary: `doctor`, `new`, `check`, `pkg` and its subcommands,
  `build` (and `build lighting`), `clean`, `run`, `test` (`list`, `run`, hidden
  `build`), `import`, `editor`, `mcp`.
- Hidden `internal` commands: `route` (one route, for an editor), `merge-driver`,
  `prepare-sdk` (`build`, for `Acacia.Sdk`), `editor` and `editor-host`.
