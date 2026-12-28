# acacia-launcher

The launcher's model: the project list and its settings, project creation,
removal and reveal, the Launcher route handlers, and starting an editor,
windowed or headless, on a project. It has no UI of its own.

Package: none. Zone: tooling.

## Responsibilities

- Owns the launcher's files under `AcaciaPaths`: settings (project and
  package roots, graphics backend), state (known, recent, and excluded
  projects, active editor sessions, single-instance `launcher.lock`),
  launch logs and cache, through `LauncherStore`.
- Enforces one desktop launcher at a time (`instance`): it takes `launcher.lock`
  and serves `launcher.sock`: `list`, `run` and `observe` over the Launcher
  routes, Focus among them, which only the open app serves and another launcher
  or an editor runs to bring it forward. Closing stops an editor still starting.
- Lists projects under the project root and those registered elsewhere,
  with their engine packages, whether the installed editor build supports
  them, and the checks the inspector shows (`ProjectCheck`).
- Creates every project (`create_project`, for the wizard, `acacia new` and
  the `Projects.Create` route) from a template or a package list, and lists
  it. Removes one by moving it to the trash or by dropping its list entry.
- Answers the Launcher routes over a `LauncherStore`, for any host, and
  records the projects editors open.
- Starts the editor that ships beside the running program and follows it: a
  windowed one through the snapshot it keeps (`acacia_editor_protocol::startup`)
  until it exits, a headless one (`acacia internal editor-host`) until the
  project's editor record says where it answers.
- Holds the presentation state the launcher UI binds to
  (`LauncherController`, `ProjectWizard`, the project list, notices and
  the opening panel); draws nothing.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `LauncherError` |
| `config` | `LauncherConfig`, `ProjectRecord`, `EditorSession`, `graphics_backend_label` |
| `store` | `LauncherStore`, `LoadedConfig`, `SetAside`, the `Trash` trait and `SystemTrash`; the settings file names the package root only when it is not the default, so a launcher that does not know the key still reads it |
| `instance`, `serve` | `LauncherInstancePaths`, `LauncherInstance` (`take_requests`), `StartLauncherOutcome`, `LauncherRequests`; the socket's answers: `run` runs one route as a finished job, `observe` finds the last 64 |
| `project` | `ProjectInfo`, `ProjectPackageInfo`, `NewProject`, `ProjectStart`, project and package roots, scanning, creation, registration, `rename_project` (closed projects only), forgetting the recent projects, reveal, package and template options; `create_package` makes the package `Packages.Create` asks for through `acacia_pkg::scaffold`, by name in the package root or in a folder it names, and never lists it; `project::checks` holds `ProjectCheck` |
| `routes` | `dispatch`: the handler of each Launcher route, its arguments, the values it answers (`project_value`, `started_editor_value`) and the error kind of each `LauncherError`; `start_editor` for a host that follows the start itself |
| `sessions` | `delete_project`, `unregister_project`, `editor_running` |
| `launch` | `launch_plan`, `launch_project`, `Launch`, `EditorLaunch`, the editor package manifest check, `resolve_editor_executable`, `current_program`; `launch::progress` holds `OpeningProgress` and `OpeningOutcome`, `launch::watch` follows a start (`follow_start`) and the editor after it (`wait_exit`), `launch::headless` spawns the headless host (`HeadlessOptions`), `launch::start` holds `StartingEditor`, either kind until it is ready, and `StartedEditor` |
| `src/time.rs` | The time as Unix seconds, ISO 8601 and the stamp in a file's name |
| `presentation` | `LauncherController`, `EditorNews`, `ProjectRemoval`, `ProjectOpen`; `list` (`ProjectList`, `ProjectSort`, the Running and Recent sections), `notices` (`Notice`), `opening` (`OpeningPanel`); `src/presentation/wizard.rs` holds `ProjectWizard` and its package rows |

## Key types

- `LauncherStore`: where the files live. `load_config` and `save_config`
  join and split the settings and state files into one `LauncherConfig`;
  `reload` brings an older copy up to date. `startup_files` names the
  `startup` directory in a project's state directory, where its editor reports.
- `NewProject`: a project to create: folder, name, what it starts from
  (`ProjectStart`), whether it may replace a folder and gets a git repository.
- `LauncherController`: the selected project, the project list, the
  wizard, the starts it follows and the open, rename, remove, reveal and stop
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

1. A windowed editor is always told its backend, so a value the launcher
   inherited never decides it.
2. Only an install ships an editor package manifest; without one every
   project counts as supported. An installed manifest is validated through
   `parse_editor_package_build_manifest`.
3. A start has no time limit: it is followed while the editor runs. Only
   a start this launcher spawned can be cancelled, which stops the
   editor; one found by its lock is only watched.
4. A project is open when a recorded session's process runs or an editor holds
   the project's lock (`acacia_editor_protocol::editor_lock`), recorded or not.
   It is never started again, deleted or unregistered (`ProjectInUse`). Sessions
   whose process exited are pruned on `load_config` and `refresh`.
5. A snapshot an earlier start left behind is never read as this one's:
   `start_editor` removes `current.json` before it spawns.
6. Removing from the list never touches disk; it is offered for every
   listed project (`removable_from_list`). Unregistering a project under
   the project root records its path in `excluded_projects` so discovery
   skips it across rescans and restarts until it is imported again. A
   missing folder never goes to the trash (`movable_to_trash`).
7. Settings and state files reject unknown keys. A file that cannot be read
   is renamed aside (`SetAside`) and its defaults are used. Each is written
   beside itself and renamed over, so no reader sees part of one.
8. Launchers, editors, `acacia new` and route hosts all write these files, so
   each change reads them again (`reload`) right before it is made and saved.
9. The list holds a folder once, however a path to it is spelled. A path to a
   project's `<name>.acaprj` file names its folder, except when creating.
10. Creating never replaces a folder unless asked (`NewProject::force`, which
    only `acacia new --force` sets), and never one an editor has open.
11. `Acacia.Launcher.Editor.Start` ends when the editor is ready: `dispatch`
    blocks until then. A headless start records no session or recent project.
    An editor outlives the program that started it.
12. Every recent project is on the list too, so forgetting the recent ones
    (`prune_recent_projects`, `clear_recent_projects`) takes none off it.

## Dependencies

- `acacia-core`, `acacia-paths`, `acacia-project`, `acacia-pkg` (package
  creation), `acacia-engine-packages`, `acacia-engine-identity`
  (`ENGINE_VERSION`), `acacia-editor-protocol` (`startup`, `editor_lock`,
  the routes and their wire types), `acacia-process-supervisor`,
  `acacia-scripting-tools` (`RouteError`); `objc2-foundation` for the macOS
  trash, `trash` elsewhere.
- Dependents: `acacia-launcher-app`, `acacia-launcher-ui`, `acacia-cli`
  (`acacia new`, the Launcher routes of `acacia run` and `acacia mcp`).

## Testing

- `src/tests/` per module, on temporary roots: `support.rs`'s `store_in` puts the project and
  package roots there too, so no test reads the user's own. `routes` goes through `dispatch`, `serve`
  through the socket's lines, `launch` runs against fake editors, `StartupReport` snapshots and
  locks the tests hold. `support.rs` also holds a fake `Trash` and an install made of this binary.
- Step: `breadth.acacia-launcher`.

## Entry points

- `LauncherStore::discover`, `LauncherController::new`,
  `project::create_project` and `routes::dispatch`.
