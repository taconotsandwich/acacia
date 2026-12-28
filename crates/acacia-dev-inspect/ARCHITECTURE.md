# acacia-dev-inspect

The `just inspect` binary: it stages each canonical sample project, opens
it in an in-process editor, plays one frame and checks the world it reads
back.

Package: `acacia-editor`. Zone: dev.

## Responsibilities

- Stages a fresh copy of every bundled template preset (or one selected
  by id), builds its native plugins, and inspects it in a child process
  with a timeout.
- Owns no editor or project logic: scaffolding, manifests and plugin
  builds come from `acacia-project`, the editor from `acacia-editor-cli`,
  the requests from `acacia-editor-protocol`.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs` | Argument dispatch: the parent run, and the hidden `_inspect-one` and `_inspect-software-adapter` modes |
| `inspect` | Sample selection, fixture builds, the child process, its process group, timeout and signal forwarding |
| `inspect::staging` | `stage_inspection_project`: scaffold into a temporary directory, write the software adapter policy, build native plugins |
| `inspect::project` | `inspect_project`: enter play, step one frame, read the play snapshot, exit play, confirm edit mode |

## Key types

- `InspectionSignalScope`: installs `SIGINT`, `SIGTERM` and `SIGHUP`
  handlers for the life of one child and restores the previous ones on
  drop; the handler kills the active child's process group.
- `SoftwareAdapterPolicy` (from `acacia-core`): `Forbid` for a plain run,
  `Require` for `_inspect-software-adapter`; written into the staged
  `<name>.acaprj` under `graphics.software_adapter`.

## Flow

1. `inspect` parses the selection with `SelectionOptions`, resolves ids
   from `bundled_template_presets`, and builds the `PLAY_CHILD` and
   `IMPORT_WORKER` fixtures from `acacia-dev-fixtures` once.
2. Per sample, `stage_inspection_project` creates the project with
   `create_project` in a `tempfile` directory and runs
   `build_runtime_plugins` in the parent.
3. The parent relaunches its own executable as `_inspect-one <project>`
   with `ACACIA_PLAY_CHILD_PATH` and `ACACIA_IMPORT_FIXTURE_WORKER_PATH`
   set, waits at most `INSPECT_TIMEOUT`, and prints `PASS` or `FAIL`
   with the child's stderr.
4. The child calls `open_in_process` and dispatches the play-mode
   requests; `validate_snapshot` requires the current node file format and
   a non-empty node list.

## Invariants and decisions

1. Native plugins build in the parent, never in the child: a cold cargo
   build outlasts the child's timeout and would read as a failed
   inspection.
2. Each sample runs in its own process group (and on Linux dies with its
   parent through `PR_SET_PDEATHSIG`); timeout, wait errors and signals
   kill the whole group, so no editor or play child outlives a run.
3. A sample is staged into a temporary copy, never inspected in place,
   so a run cannot alter the canonical sample.
4. The child always leaves play mode and must report `Edit` before the
   result counts.

## Dependencies

- `acacia-core`, `acacia-dev-fixtures` (fixture binaries),
  `acacia-dev-support` (exit, selection, workspace root),
  `acacia-editor-cli`, `acacia-editor-protocol`, `acacia-project`;
  `toml_edit`, `tempfile`, `wait-timeout`, and `libc` on Unix.
- Dependents: none; the `inspect` recipe in `justfile` runs it.

## Features

- `editor-package-acacia-rendering2d` and
  `editor-package-acacia-rendering3d` turn on the matching
  `acacia-editor-cli` packages so the editor describes every component
  the samples seed. `just inspect` turns both on.

## Testing

- `src/tests/inspect/mod.rs`: selection order, help, staging isolation,
  and `interrupt_kills_the_inspection_process_group` with its helper
  processes. `tests/integration/command_help.rs` runs the binary's help
  with an empty `PATH`.
- Steps: `fast.dev-tests-inspect`. The crate is in `NAMED_STEP_PACKAGES`,
  so it has no breadth step; its steps hold the `acacia-dev-test-bin`
  lane (`BIN_LANES`).

## Entry points

- The `acacia-dev-inspect` binary, run by `just inspect [all|<sample>]`.
