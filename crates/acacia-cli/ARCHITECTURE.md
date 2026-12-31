# acacia-cli

The `acacia` command-line tool: one clap binary whose commands parse arguments and hand the work to
the crate that owns it (build, run, import, test, packages, scaffolding).

Package: none. Zone: tooling.

## Responsibilities

- Owns the command surface: names, flags, defaults, exit codes, `--json` reports, `--watch`, the
  global `--trace-out` and the hidden `--worker-job` and `--cancel-on-stdin-close`.
- Decides where each route call of a command or an MCP client runs: here, in the editor that has the
  project open, or in the launcher app. `run <ROUTE>`, `list` and `stream` take any route by name.
- Serves the `Acacia.Project` routes, most of which have a command as their short form, and owns the
  commands no other crate holds: `check`, `doctor`, `pkg`, the node-file merge driver and `--watch`.
- Holds no build, run, import, test, editor or MCP protocol logic; the crates of `Dependencies` do,
  each behind a feature.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs` | The binary: `Cli`, `Commands`, `PkgAction`, `InternalAction`, and `run_cli`, which turns each command into one call on its owning crate; only it finds the user's `LauncherStore`, which the commands are handed |
| `routes` | `ROUTES`, one entry per Project route served here with its handler; `run_in_foreground` and `run_all_in_foreground`, which ask `router` before they run a call here; `routes::hosted_run` runs the steps of a call or a batch and `routes::job_record` keeps its job in the project; `work_for` and `run_for_parent` make the process a worker, which ends the record of the job an editor made and is cancelled when its stdin ends |
| `router` | `destination`, who runs a call or why nobody does; `send`, which hands it to the open editor or the launcher app; `run_elsewhere`, which also follows the editor's job to its end; `observe`, a look at the open editor's events or at a job's record; `list`, the routes served here and in the open editor |
| `route_commands` | `cmd_run_routes`, `cmd_list` and `cmd_stream`: the commands that take a route by name and print JSON |
| `check`, `validate_node` | The check route, `CheckArgs`, `cmd_check` and `NodeValidator`: a project (manifest, compiled packages and non-ignored `.acacia` assets respecting `.acaciaignore`), a node directory, one node file or stdin (`-`), decoding components via `acacia_build::NodeComponentValidator` (or core descriptors without `build`), or a DLC catalog against its base |
| `doctor` | The doctor route and `cmd_doctor`: loads the project manifest and probes `cargo`, `rustc` and `git`, and reports the pinned .NET SDK version and whether it is provisioned (not provisioned is information: the first managed build downloads it) |
| `build`, `run` | The build, clean and run routes with `BuildArguments`, `CleanArguments`, `RunArguments` and their verbs, over `acacia-build` and `acacia-run`; `default_native_target`. `run --plan` runs a Play plan, which decides the target, role and inspection of its instances |
| `new_project`, `rename` | `cmd_new` (through `acacia_launcher::project::create_project`); `cmd_rename` and `Acacia.Project.Rename` (`rename_project`, preserving `[project].save_name` and folder) |
| `pkg` | The Packages routes and the `acacia pkg` commands that are their short forms (`src/pkg/route.rs`: arguments, handlers, verbs), and `new`, which has no route and calls `acacia_pkg::scaffold::create_package` itself; `PackageEntry`, one package of `packages.lock`; `src/pkg/override_path.rs` finds the machine-local override file; `engine_packages` serves the engine package list and set enabled routes |
| `project_test` | `acacia test`: `TestAction` (`--suite cargo\|engine`) over `TestRunner`; the test list and test run routes, with `TestArguments` (`src/project_test/arguments.rs`) shared by both and built from the flags; `src/project_test/output.rs` prints human, JSON and JSON Lines results and `src/project_test/reports.rs` turns a run into its outcome, while the runner saves the report files the project's testing settings name, so no flag or route argument names a path for them; hidden `test build` is the editor's image build and no route, whose Player image stays in its product's `bundle` because the editor starts it after the command ends |
| `import` | The import route (`ImportArguments`, `cmd_import`) over `acacia-import-cli`: every asset, the named `paths` or a model `source` to stage. With no editor open it imports through the service `acacia_build::build::open_import_service` opens, which hosts the project's C# importers when its assets bind one |
| `bake_lighting` | `BuildAction`, the lighting bake route (`BakeArguments`) and `cmd_bake_lighting` over `acacia-lightbake` |
| `scripts` | With `editor`, the script create and script build routes over `acacia_editor_cli::scripts`; build stages go to stderr |
| `mcp` | `McpArgs` and `cmd_mcp`: the project or editor and the transport of a server, from flags or the `ACACIA_EDITOR_MCP_*` variables (the HTTP tokens from the variables only); `mcp::host` answers the server's tool calls over `router`, `mcp::jobs` holds the jobs it runs here (`HostedJobs`) |
| `watch` | `Input`, `project_inputs` and `rerun_on_change` |
| `merge_tool` | `cmd_merge_tool`: `three_way_merge` of node files for git |
| `error`, `manifest` | `CliError`, wrapping each owning crate's error and CLI command failure variants; `manifest` re-exports `acacia_project::manifest` |

## Key types

- `Commands`: the subcommands; feature-gated variants need their feature.
- `CliError`: every command returns it; `main` prints `error: ...` and exits with its `exit_code`:
  130 for cancelled work, 1 for any other failure.
- `RouteCall`, `RouteReport`, `RouteReply`: a handler's input, outcome and job.

## Flow

1. `main` (with `editor`) enables modifiable assemblies and installs `EnvOverrides`, parses `Cli`,
   then starts logging (`warn`, or `info` for `internal editor-host`) on stderr.
2. `run_cli` dispatches. Build and run fall back to the host's target; without
   `--import-cache-retry`, `build` and `import` follow the project's setting.
3. `pkg install` checks out the entries of `packages.lock` not under a local override, after it
   resolved `[packages]` against `DEFAULT_REGISTRY_URL` when there is no lock. `add`, `remove` and
   `update` edit both files, then install. `new` and `publish` act on a package folder, with no job.
4. A route's verb passes its options as arguments to `routes::run_in_foreground`. With an editor
   open on the project, the router sends the call there, prints the job's id and progress on stderr
   and reads its result. Otherwise `HostedRun` checks the arguments against the `RouteSpec`, writes
   a running `Job`, calls the handler and writes the outcome (an oversized result as an artifact).
   Either way the verb prints the value; `run <ROUTE>` prints it as one line of JSON.

## Invariants and decisions

1. The CLI owns no build validation; its manifest names neither `acacia-core` nor `acacia-loader`.
2. `check` and `doctor` write only job records. `check` reports every failing input.
3. `--watch` re-executes its command line without `--watch` as a child in its own process group,
   restarting on input writes after `QUIET` (closing stdin cancels; `CANCEL_GRACE` kills). It skips
   hidden entries (except `.acaciaignore`), `.acaciaignore` matches, `bin`, `obj`, `target` and
   `caches`, and reloads `.acaciaignore` rules on change.
4. `pkg` keeps `<name>.acaprj` formatting through `toml_edit`. `lockfile_entry` builds every lock
   entry, so path dependencies and overrides never reach `packages.lock`. `remove` refuses, before
   it writes either file, a name `validate_package_name` refuses and a package another entry depends
   on. `publish` commits, tags `v<version>` and pushes; only the push may fail, with a warning.
5. On Linux `build.rs` exports the binary's `acacia_*` symbols, where CoreCLR finds its `acacia_ffi`
   entry points, and sets the run path `$ORIGIN/../lib`.
6. A job's `value` is the `--json` report (the `--format json` output of `test`, a bake's files
   written and warnings). The first Ctrl-C cancels the route's work, whose job ends `Cancelled`; the
   second ends the process. A cancelled build that leaves processes behind ends `Failed`. A
   cancelled test run keeps its report. Package commands heed the flag between steps.
7. A test route prints as it works only in the `format` its caller names.
8. A route's scope decides its place: Launcher routes run here (`Acacia.Launcher.Focus` in the
   launcher app), Project routes in the open editor or, with none open, here, Session and Window
   routes in the editor only. A batch runs in one place; only Session routes take `atomic` or
   `expectRevision`. A worker never asks the router, so an editor's work cannot come back to it. A
   call an editor took never runs again here: its job is `Interrupted` if the editor closes first.
9. `acacia mcp` runs each call it does not forward on a thread of its own, as a job on a `JobBoard`
   and in the project's records, and answers it at once. It keeps as many as an editor session. Its
   end cancels them, waits up to `CLOSE_WAIT` and leaves them `Interrupted`.
10. `run <ROUTE>` and `acacia mcp` work in the project folder, as an editor's workers do, so a
    relative path in the arguments names one file wherever the route runs. Their stdout holds the
    answers alone: what a handler or a child process prints goes to stderr.

## Dependencies

- Always: `acacia-editor-protocol` (route specs, the job store), `acacia-editor-client` (the open
  editor and the launcher app), `acacia-scripting-tools` (`RouteError`), `acacia-launcher` (`new`,
  the Launcher routes), `acacia-project` (manifest, templates), `acacia-pkg`, `acacia-node` (parse
  and merge), `acacia-asset`, `acacia-fs` (`watch`), `acacia-paths` (generated folders),
  `acacia-process-supervisor` (tracing, captured runs, stdout), `acacia-engine-identity`
  (`--version`), `acacia-scripting-build` (the .NET SDK lookup).
- Behind features: `acacia-build`, `acacia-run`, `acacia-import-cli`, `acacia-editor-cli`,
  `acacia-editor-mcp`, `acacia-lightbake`, `acacia-test`, `acacia-test-runner`;
  `acacia-gpu-test-support`, `acacia-light3d` for tests.
- No crate depends on the library. `acacia-dev-bundle` and `acacia-dev-fixtures` build the binary.

## Features

- `build`, `run`, `test`, `lighting`, `import`, `editor`: the command families. `default` holds the
  first four; `full` adds the others; `run`, `lighting` and `import` imply `build`.
  `import-worker-fixtures` is `editor` with its import worker fixtures.
- The engine package features (`acacia-rendering`, ...) are generated by `just packages sync
  --write` from the package catalog. Each forwards the package to `acacia-build`, `acacia-run`,
  `acacia-test-runner`, `acacia-import-cli` and the editor CLI's `editor-package-*` feature, and
  adds the package's `cli_feature_entries`: `acacia-agent` brings `acacia mcp`.

## Testing

- `src/tests/`: command parsing, feature families (`lib`), the route table and its job records
  (`routes`), where calls run (`router`, against a stand-in editor), `route_commands`, `watch`,
  `build`, `bake_lighting`, `import` (a project's C# importer with no editor open), `mcp`.
- `tests/integration/` is one binary: `command_output` (help, version, the routes' verbs and job
  records, Ctrl-C, trace, watch), `build_requests` (invalid build/host rejection), `editor_sessions`
  (`reviewed.rs` drives `tests/fixtures/editor_authoring`, `agent_tasks.rs` drives a session through
  `acacia mcp`, `project_routes.rs` a session's workers, `routing.rs` where each verb runs,
  `any_route.rs` and, through `acacia mcp`, `agent_routes.rs` where routes of each scope run), `mcp`
  (stdio, HTTP, tokens, TLS, logging, the server's own jobs), `managed_sdk` (C# package SDK pin),
  `pkg_install`, `project_test_process`, `network_manifest`, `net_impairment_readiness`. Ignored,
  run by step: `import_workflows`, `persistence` via `cli_support`, `managed_sdk::rust_inert`,
  `linux_editor_hierarchy` (virtual KWin Wayland + EIS), `android_export`, `ios_export`, `linux_export`,
  `web_export`, `web_motion_sensors` via `export_support`, `nostd_export`, `server_images`.
- `tests/backend_conformance.rs` and `tests/net_impairment.rs` (ignored) launch products through
  `tests/product_harness/`; `examples/network_workloads.rs` drives the network benchmark.
- Steps: `breadth.acacia-cli`, `breadth.acacia-cli.editor-sessions`, `fast.cli-command-output`,
  `fast.cli-bake-lighting`, `fast.cli-import-workflows`, `fast.cli-managed-sdk`,
  `fast.cli-persistence`, `fast.test-framework-cli`, `fast.test-framework-cli-process`,
  `release.cli-minimal-build`, `release.cli-default-build`, `release.cli-full-build`,
  `isolation.cli-nostd-export`, `web.cli-export`, `dogfood.backend-conformance`,
  `android.cli-export`, `ios.cli-export`, `android.cli-export-device`, `linux.cli-export`,
  `linux.editor-hierarchy`, `formal.reachability.benchmark-workloads`, `net.server-base-images`,
  `net.image-publish`, `net.server-images`, `net.kubernetes`, `net.impairment`,
  `gpu.acacia-cli-fixture`, `breadth.acacia-cli.import` (the `import` route tests, with C#).

## Entry points

- The `acacia` binary: `doctor`, `new`, `rename`, `check`, `pkg` and its subcommands, `build` (and `build
  lighting`), `clean`, `run` (the game, or a route), `list`, `stream`, `test` (`list`, `run`, hidden
  `build`), `import`, `mcp`.
- Hidden `internal` commands: `route` (one route, for an editor), `merge-driver`, `prepare-sdk`
  (`build`, for `Acacia.Sdk`), `editor` and `editor-host`.
