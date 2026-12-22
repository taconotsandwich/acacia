# acacia-launcher

The launcher's model: the project list and its settings, project
creation, removal and reveal, and starting the installed editor on a
project and following its start. It has no UI of its own.

Package: none. Zone: tooling.

## Responsibilities

- Owns the launcher's files under `AcaciaPaths`: settings (project root,
  graphics backend), state (known, recent, and excluded projects, active
  editor sessions, single-instance `launcher.lock`), launch logs and
  cache, through `LauncherStore`.
- Enforces one desktop launcher instance at a time through `instance`:
  takes `launcher.lock` and binds the Unix control socket `launcher.sock`
  so another launcher or editor asks the running launcher to focus and
  exits without opening a second window.
- Lists projects under the project root and those registered from
  elsewhere, with their engine packages, whether the installed editor
  build supports them, and the checks the inspector shows
  (`ProjectCheck`).
- Creates projects through `acacia_project::scaffold`, by package list
  or template, and removes them by moving to the trash or by dropping the
  list entry only.
- Starts the editor that ships beside the launcher, follows its start
  through the snapshot the editor keeps (`acacia_editor_protocol::startup`)
  and watches it until it exits.
- Holds the presentation state the launcher UI binds to
  (`LauncherController`, `ProjectWizard`, the project list, notices and
  the opening panel); draws nothing.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `LauncherError` |
| `config` | `LauncherConfig`, `ProjectRecord`, `EditorSession`, `graphics_backend_label` |
| `store` | `LauncherStore`, `LoadedConfig`, `SetAside`, the `Trash` trait and `SystemTrash` |
| `instance` | `LauncherInstancePaths`, `LauncherInstance`, `StartLauncherOutcome`, `focus_running` |
| `project` | `ProjectInfo`, `ProjectPackageInfo`, project root, scanning, creation, registration, reveal, package and template options; `project::checks` holds `ProjectCheck` |
| `sessions` | `delete_project`, `unregister_project`, `editor_running` |
| `launch` | `launch_plan`, `launch_project`, `Launch`, `EditorLaunch`, the editor package manifest check, `resolve_editor_executable`; `launch::progress` holds `OpeningProgress` and `OpeningOutcome`, `launch::watch` follows a start (`follow_start`) and the editor after it (`wait_exit`) |
| `presentation` | `LauncherController`, `EditorNews`, `ProjectRemoval`, `ProjectOpen`; `list` (`ProjectList`, `ProjectSort`, the Running and Recent sections), `notices` (`Notice`), `opening` (`OpeningPanel`); `src/presentation/wizard.rs` holds `ProjectWizard` and its package rows |

## Key types

- `LauncherStore`: where the files live. `load_config` and `save_config`
  join and split the settings and state files into one `LauncherConfig`.
  `startup_files` names the `startup` directory in a project's state
  directory, where its editor reports.
- `LauncherController`: the selected project, the project list, the
  wizard, the starts it follows and the open, remove, reveal and stop
  actions a UI calls. `take_news` hands over each start that ended and
  each editor that closed (`EditorNews`).
- `EditorLaunch`: a spawned editor, its `StartupFiles`, and the point in
  its log where this launch's output starts.
- `OpeningProgress`: one start as the launcher sees it: the editor's last
  `StartupSnapshot`, whether it can be cancelled, and its
  `OpeningOutcome` (`Ready`, `Failed`, `Cancelled`, `Exited` with the log
  tail, `NotStarted`, `Unfollowable`).
- `ProjectCheck`: a problem with a project; `blocks_open` says whether
  the editor can open it anyway.

## Flow

`LauncherController::open` returns `ProjectOpen::Opening` while a start
of the project is followed. Otherwise `launch_project` resolves the
editor in the install layout (`InstallLayout`, `Tool::Editor`) and
refuses a project whose packages the editor build lacks
(`UnsupportedEditorPackages`). `start_editor` returns
`Launch::AlreadyOpen` when `editor_running` finds an editor on the
project. Otherwise it removes the last start's `current.json`, appends
the editor's output to a per-project log, spawns the editor with
`ACACIA_GRAPHICS_BACKEND` and `ACACIA_EDITOR_STARTUP_DIR` set, and
records the session and recent entry. A thread then runs `follow_start`,
which reads the snapshot every 50 ms until its verdict, a cancel or the
editor's exit, and `wait_exit`, which watches an opened editor until it
closes and says how it ended when it did not exit cleanly. Both ends
reach the UI through `take_news`. `refresh` also follows the editors this
launcher did not start, windowed or headless, found by the lock each
holds on its project. One that has a snapshot of its own is followed from
there; one that reports no start counts as open. `opening_panel`
weighs each step by how long it took in the project's `last.json`.

## Invariants and decisions

1. The editor is always told its backend, so a value the launcher
   inherited never decides it.
2. Only an install ships an editor package manifest; without one every
   project counts as supported. An installed manifest is validated through
   `parse_editor_package_build_manifest`.
3. A start has no time limit: it is followed while the editor runs. Only
   a start this launcher spawned can be cancelled, which stops the
   editor; one found by its lock is only watched.
4. A project is open when a recorded session's process runs or an editor
   holds the project's lock (`editor_lock` in `acacia-editor-protocol`),
   which also finds editors no session records. An open project is never
   started again, deleted or unregistered
   (`ProjectInUse`). Sessions whose process exited are pruned on
   `load_config` and `refresh`.
5. A snapshot an earlier start left behind is never read as this one's:
   `start_editor` removes `current.json` before it spawns.
6. Removing from the list never touches disk; it is offered for every
   listed project (`removable_from_list`). Unregistering a project under
   the project root records its path in `excluded_projects` so discovery
   skips it across rescans and restarts until it is imported again. A
   missing folder never goes to the trash (`movable_to_trash`).
7. Settings and state files reject unknown keys. A file that cannot be
   read is renamed aside (`SetAside`) and its defaults are used, so one
   bad file never stops the launcher. Each file is written beside itself
   and renamed over itself, so another launcher never reads part of one.

## Dependencies

- `acacia-core`, `acacia-paths`, `acacia-project`,
  `acacia-engine-packages`, `acacia-engine-identity` (`ENGINE_VERSION`
  for the engine version check), `acacia-editor-protocol` (`startup`,
  `editor_lock`),
  `acacia-process-supervisor`; `objc2-foundation` for the macOS trash,
  `trash` elsewhere.
- Dependents: `acacia-launcher-app` and `acacia-launcher-ui`.

## Testing

- `src/tests/` per module: `store`, `sessions`, `project` (with
  `checks`), `launch` (with `progress` and `watch`, against fake editors,
  snapshots written through `StartupReport` and project locks the tests
  hold) and `presentation`
  (`list`, `notices`, `opening`, `wizard`), on temporary roots through
  `LauncherStore::at`. `src/tests/support.rs` holds the shared helpers
  and a fake `Trash`.
- Step: `breadth.acacia-launcher`.

## Entry points

- `LauncherStore::discover` and `LauncherController::new`.
