# acacia-launcher

The launcher's model: the project list and its settings, project
creation, removal and reveal, and starting the installed editor on a
project and waiting for its verdict. It has no UI of its own.

Package: none. Zone: tooling.

## Responsibilities

- Owns the launcher's files under `AcaciaPaths`: settings (project root,
  graphics backend), state (known and recent projects, active editor
  sessions), launch logs and cache, through `LauncherStore`.
- Lists projects under the project root and those registered from
  elsewhere, with their engine packages and whether the installed editor
  build supports them.
- Creates projects through `acacia_project::scaffold`, by package list
  or template, and removes them by moving to the trash or by dropping the
  list entry only.
- Starts the editor that ships beside the launcher and reads its startup
  verdict from the launch log.
- Holds the presentation state the launcher UI binds to
  (`LauncherController`, `ProjectWizard`); draws nothing.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `LauncherError`, `LauncherConfig`, `LauncherStore`, `ProjectInfo`, `ProjectPackageInfo`, `EditorLaunchPlan`, the `Trash` trait and `SystemTrash` |
| `project` | Project root, scanning, creation, registration, package and template options |
| `lifecycle` | `delete_project`, `unregister_project`, `active_session_pid`, `reveal_project` |
| `launch` | `launch_plan`, `launch_project`, `EditorLaunch`, `EditorStartup`, the editor package manifest check, `resolve_editor_executable` |
| `presentation` | `LauncherController`, `ProjectRemoval`, `ProjectOpen`, dialog and detail text; `src/presentation/wizard.rs` holds `ProjectWizard` and its package rows |

## Key types

- `LauncherStore`: where the files live. `load_config` and `save_config`
  join and split the settings and state files into one `LauncherConfig`.
- `LauncherController`: the selected project, the project list, the
  wizard and the open, remove and reveal actions a UI calls.
- `EditorLaunch`: a spawned editor and the point in its log where this
  launch's output starts.

## Flow

`LauncherController::open` returns `ProjectOpen::AlreadyOpen` when a live
session holds the project. Otherwise `launch_project` resolves the editor
in the install layout (`InstallLayout`, `Tool::Editor`), refuses a project
whose packages the editor build lacks (`UnsupportedEditorPackages`),
appends the editor's output to a per-project log, records the session and
recent entry, and spawns the editor with `ACACIA_GRAPHICS_BACKEND` set. A
thread then runs `wait_for_startup`, which tails the log from the pinned
offset for a `StartupStatus` line and reports `Ready`, `Failed` or
`TimedOut` after `EDITOR_STARTUP_TIMEOUT`.

## Invariants and decisions

1. The editor is always told its backend, so a value the launcher
   inherited never decides it.
2. Only an install ships an editor package manifest; without one every
   project counts as supported.
3. A session whose process has exited is pruned on the next
   `load_config`, since nothing watches an editor close. A project with a
   live session is never deleted or unregistered (`ProjectInUse`).
4. Removing from the list never touches disk; it is offered for missing
   and external projects (`removable_from_list`). A missing folder never
   goes to the trash (`movable_to_trash`).
5. Settings and state files reject unknown keys.

## Dependencies

- `acacia-core`, `acacia-paths`, `acacia-project`,
  `acacia-engine-packages`, `acacia-editor-protocol` (`StartupStatus`),
  `acacia-process-supervisor`; `objc2-foundation` for the macOS trash,
  `trash` elsewhere.
- Dependents: `acacia-launcher-app` and `acacia-launcher-ui`.

## Testing

- `src/tests/lib/` (`projects`, `launch_and_lifecycle`) and
  `src/tests/presentation/` (`wizard`), on temporary roots through
  `LauncherStore::at` and fake `Trash` implementations.
- Step: `breadth.acacia-launcher`.

## Entry points

- `LauncherStore::discover` and `LauncherController::new`.
