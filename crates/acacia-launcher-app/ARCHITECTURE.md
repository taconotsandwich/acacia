# acacia-launcher-app

The launcher application: an Acacia tool project whose application plugin
loads the launcher's settings into the UI script's state and answers its
folder and delete requests with native dialogs.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Declares the launcher as a project (`acacia-launcher.acaprj`, kind `tool`) with its
  startup world, UI documents and icons, and two native plugins: this
  crate and the `acacia-launcher-ui` script crate.
- Registers the `acacia-launcher` `ApplicationPlugin`, which builds the
  `LauncherController` from the user's files and adds `LauncherState`.
- Shows the folder picker and the delete confirmation through `rfd` and
  hands each answer back to `LauncherState`.
- Claims the single-instance launcher lock and control socket through
  `acacia-launcher`'s `LauncherInstance`, which serves the Launcher routes
  on the socket; a duplicate start runs `Acacia.Launcher.Focus` on it
  (handing any `.acaprj` paths from argv over the control socket) and
  exits via `AppExit` before opening a window, while the running launcher
  rescans projects, focuses its window, and opens `.acaprj` manifests
  received from `PendingOpenFiles` (argv and macOS `NSApplicationDelegate`
  `application:openURLs:`) or the control socket through
  `open_project_in_state`.

## Layout

| Path | Responsibility |
|---|---|
| `src/lib.rs` | The `APPLICATION_PLUGINS` entry and its `install` |
| `src/native_dialogs.rs` | The dialog system, `delete_buttons` and `removal`; serves the UI's file inputs their file dialog (`serve_file_dialogs`) |
| `acacia-launcher.acaprj` | Project manifest: engine packages, startup world, native plugins |
| `assets/ui/` | `launcher.html` and the components it links (`project_list.html`, `inspector.html`, `startup_progress.html`, `new_project.html`, `settings.html`, `notice.html`, `tooltip.html`), `theme.css` and `fonts/` (generated from `acacia-editor-theme`), `launcher.css` and icons |
| `assets/worlds/main.acacia` | Startup world holding the `LauncherShell` canvas |
| `assets/scripts/rust/` | The `acacia-launcher-ui` crate |
| `imports/`, `settings/` | The project's import registry and player settings |

## Key types

- `LAUNCHER`: the `ApplicationPlugin` whose `install` runs
  `LauncherStore::discover`, `load_config`,
  `current_editor_package_manifest` and `template_presets`, builds
  `LauncherState` with the boot's `EngineBuildIdentity`, opens the dark
  window maximized with its title, keeps its minimum size and, when it is
  first restored smaller, gives it the project's default size, both in
  physical pixels at the window's scale (`keep_window_sizes`, through
  `acacia-window`'s `LogicalSizes`), and exposes
  `LauncherState`, `UITextEditQueue` and the window resources
  (`WindowInputFrames`, `WindowCommands`, `WindowMenus`, `Windows`,
  `TextInputClaims`) to native scripts.

## Invariants and decisions

1. One native dialog is open at a time. A pending folder request goes
   before a pending delete request, and each answer clears the open flag
   through `folder_result` or `delete_result`.
2. The delete dialog offers only the removals the `DeleteRequest` allows
   and maps the pressed button back by its label; any other answer keeps
   the project.
3. A dialog answer wakes the host through `FrameDemand`, and the script
   shows it on the next frame.
4. The launcher starts without the editor or its package manifest: the
   problem becomes a notice, and a missing editor only blocks opening
   projects (`open_blocked`). A settings or state file `load_config` set
   aside becomes a notice too.

## Dependencies

- `acacia-launcher`, `acacia-launcher-ui`, `acacia-project`,
  `acacia-ui-mount`, `acacia-runtime`
  (features `application`, `scripting-rs`, `acacia-ui`, `wgpu-alternative`),
  `acacia-app`, `acacia-ecs`, `acacia-window` with
  `editor-native-dialogs`, `rfd`, `tracing`.

## Testing

- `src/tests/lib/`: the window opens maximized and titled, is never
  smaller than the project list beside the inspector needs at any scale,
  and takes its opening size at its scale when first restored smaller.
- `src/tests/native_dialogs/`: the buttons offered per request and the
  removal chosen per answer.
- Step: `breadth.acacia-launcher-app`.

## Entry points

- The `acacia-launcher` application plugin, run when the project starts.
