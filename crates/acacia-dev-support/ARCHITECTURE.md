# acacia-dev-support

What the repository's development tool crates share: finding the
workspace, running helper processes safely, reading tool pins, sampling
the host, the default engine profile, and the shape of a Just task
binary.

Package: none. Zone: dev.

## Responsibilities

- Owns the conventions every task binary follows: how it starts, how it
  parses arguments, how it prints help, how it reports failure, and the
  engine profile it resolves when no selector is given
  (`DEFAULT_ENGINE_PROFILE`).
- Owns contained helper processes (`run_captured_command`,
  `run_relayed_command`), workspace path resolution, `git ls-files`
  enumeration, Cargo metadata and target directories, and host telemetry.
- Owns the closed vocabularies other dev crates validate against: step
  needs (`step_needs`) and capability probes (`ProbeKind`).
- Holds no check, step or policy of its own; those live in the crates
  that depend on it.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs`, `arguments` | `DEFAULT_ENGINE_PROFILE`, `workspace_root` (`WorkspaceRootError`), `task_exit`, `print_task_help`, `simple_task` (`SimpleTaskError`), `SelectionOptions`, `require_tool_in_path` (`ToolRequirementError`); `prepare_clap_args`, `parse_clap` (`ParseArgsError`) |
| `environment` | `drop_cargo_run_environment` and `positive_env_usize` (`EnvVarError`) |
| `process`, `process_unix`, `process_helpers` | `run_captured_command`, `run_relayed_command` and `VERIFIER_HELPER_TIMEOUT`; Unix termination-signal handling; `exit_status_label` |
| `workspace_metadata`, `cargo_target` | `cargo metadata --no-deps` through a contained helper (`WorkspaceMetadataError`); `cargo_target_dir`, `current_host_triple`, `CargoTestTarget` |
| `workspace_artifacts` | `resolve_workspace_path` and `require_produced` (`WorkspaceArtifactError`) for declared step outputs |
| `git_source_files` | `enumerate` and `collect_workspace_files` (`GitSourceFilesError`) over `git ls-files --cached -z` |
| `dev_tools`, `kani_setup` | `PINS` from `.config/dev-tools.toml`; Kani and CBMC version and setup checks (`KaniSetupError`) |
| `step_needs`, `probe_kind` | `TOOL_NEEDS`, `ENV_NEEDS`, `StepNeedError`; the `ProbeKind` list and names |
| `host_telemetry` | Process-tree, memory, load, disk and GPU sampling per OS (`HostTelemetryError`); child CPU accounting; text parsers in `src/host_telemetry/parsers.rs` |
| `test_support` | `assert_command_help` for the task binaries' integration tests |

## Key types

- `DevTools`: the pinned tool versions; `PINS` is parsed once from the
  copy of `.config/dev-tools.toml` compiled into the crate.
- `ProbeKind`: every host capability a probe can report, with the
  kebab-case name steps and probes agree on.
- `CargoTestTarget`: which libtest target a generated step runs (`Lib`,
  `Bin`, `IntegrationTest`, `DocTests`).
- `HostSnapshot`, `ProcessSample`, `GpuUsage`: what `host_telemetry`
  returns to the profiler in `acacia-dev-check`.

## Invariants and decisions

1. `run_captured_command` leaves nothing running: the helper runs under
   `ProcessContainment`, its descendants are killed on every path,
   including a normal exit that left background children, and a timeout
   or termination signal returns an error only after the tree is gone.
   On Unix a signal that arrives with no helper active exits at once with
   `128 + signal`. `run_relayed_command` runs a helper the same way and
   also writes its output to this process's stdout and stderr while it
   runs: a tool that needs the text of a helper that builds uses it, so
   the step runner sees the build's lines as it goes on and keeps its
   time out of the step's timeout.
2. A task binary calls `drop_cargo_run_environment` first in `main`. The
   package variables `cargo run` sets (`CARGO`, `OUT_DIR`, `CARGO_PKG_*`,
   `CARGO_MANIFEST_*`) would make child builds rerun build scripts that
   watch them, so the binary runs itself again without them: `exec` on
   Unix, a waited child on Windows. The process environment is never
   changed in place.
3. Tool pins are compiled in because the Kani export and contract checks
   run with no workspace root. Dev tools only check pins and point at
   `INSTALL_HINT`; they never install a tool.
4. Step needs are a closed list: an unknown or repeated need is an
   error, so a typo in step metadata cannot silently skip a requirement.
5. A declared artifact is accepted only as a nonempty regular file under
   the root, reached without symlinks and executable when declared so.
6. Every task reports failure one way: `just task: <message>` on stderr
   and a failing exit code, through `task_exit`.
7. `DEFAULT_ENGINE_PROFILE` is the one default of every task that takes
   `--engine-profile`: `core`. The verifier, lint, coverage, proofs,
   package plans, bundles and benchmarks resolve it when no selector is
   given, so a wider profile runs only when it is named.

## Dependencies

- `acacia-fs` (`find_executable`) and `acacia-process-supervisor`
  (`ProcessContainment`); no engine crate.
- Must not link engine crates: `ci_tools_do_not_link_engine_crates` in
  `acacia-dev-policy` (`dependency_contract`) allows only the dev tools
  and a fixed utility set.
- Dependents: `acacia-dev-check`, `acacia-dev-catalog`,
  `acacia-dev-packages`, `acacia-dev-formal`, `acacia-dev-policy`,
  `acacia-dev-probe`, `acacia-dev-fixtures`, `acacia-dev-bundle`,
  `acacia-dev-docs`, `acacia-dev-inspect`, `acacia-bench`,
  `acacia-ltc-table`.

## Testing

- Unit tests in `src/tests/`, one module per tested module, included
  through `#[path]`; the `process` tests spawn real helper trees and
  check containment, timeouts, signals and relayed output.
- Step: `fast.dev-tests-support`. The crate is in `NAMED_STEP_PACKAGES`,
  so it has no breadth step.

## Entry points

- No binary. Each dev task binary's `main` starts with
  `drop_cargo_run_environment` and ends with `task_exit`.
