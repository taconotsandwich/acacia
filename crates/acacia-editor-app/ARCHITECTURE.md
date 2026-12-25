# acacia-editor-app

The windowed editor: an Acacia tool project whose application plugin
starts the editor session on its own thread, opens the live control
socket, and exposes the session and window resources to the
`acacia-editor-ui` shell script that draws every panel.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Declares the editor as a project (`acacia.toml`, kind `tool`) with its
  startup world, UI documents and two native plugins: this crate and the
  `acacia-editor-ui` script crate.
- Registers the `acacia-editor` `ApplicationPlugin`, whose `install`
  takes the editor lock of the project it was started on (`Opening`),
  spawns the `SessionThread` with the editor services, activates
  extensions and runs session frames, at most one every `SESSION_FRAME_INTERVAL`.
- Exposes `SessionHandle`, the window resources and the editor UI resources to native scripts.
- Opens the live control endpoint (`--serve`), or one named after the process; the editor record
  of the project names it for `acacia run`, `list` and `stream`.
- Reports its start to the launcher that started it (`EditorStartup`):
  each step from boot to the window, then Ready once the shell document
  shows, into the directory `ACACIA_EDITOR_STARTUP_DIR` names. It looks
  at the documents after each frame only until it has reported Ready.
- Provides the native side of the shell: floating panel windows,
  dialogs through `rfd`, dark window chrome, title and window sizes (named in logical pixels, kept by
  `acacia-window`'s `keep_logical_sizes`), surface frames from the World Views, asset thumbnails as UI images, and the
  return to the launcher (`PlatformRequest::ReturnToLauncher` quits through
  the document workflow, focuses a running launcher when one holds its
  control socket, and otherwise starts the install's launcher once the
  quit proceeds).
- Loads the UI documents editor code shows in its windows by asset id.
- Links the package editor crates per engine package through `package_editors`.

## Layout

| Path | Responsibility |
|---|---|
| `src/lib.rs` | The `APPLICATION_PLUGINS` entry, `install_editor` and the editor registry |
| `src/opening.rs` | `Opening`: the startup project and its editor lock |
| `src/services.rs`, `src/startup.rs`, `src/arguments.rs` | Service construction, startup reporting, command line |
| `src/control.rs` | The control endpoint (Unix only) |
| `src/native_windows.rs` | Floating panel windows and their opening and minimum size; drag, actions and session sync in `src/native_windows/` |
| `src/native_dialogs.rs` | Project, rebuild, window close and save dialogs; the return to the launcher; the UI's file inputs' file dialog (`serve_file_dialogs`) |
| `src/surfaces.rs`, `src/asset_images.rs` | World View frames and thumbnails handed to the UI; a session told to close asks the UI to quit, as Exit does |
| `src/chrome.rs`, `src/presentation.rs`, `src/editor_ui_documents.rs` | Window chrome theme and title, the main window's minimum size and its opening size, the project's default size, editor DOM presentation endpoint (binding `acacia_ui_ffi::bind_dom_fallback` on the session thread), editor UI documents (one whose import or linked stylesheet does not decode asks `request_failed_load_retry` to import it from source) |
| `src/package_editors.rs` | Generated `register` calls and `LinkedPackageEditor` registrations of the package editor crates |
| `assets/ui/`, `assets/worlds/main.acacia` | The shell's HTML, CSS (`theme.css` and `fonts/` generated from `acacia-editor-theme`), and the world holding `EditorShell` |
| `assets/scripts/rust/` | The `acacia-editor-ui` crate |
| `imports/`, `settings/` | The project's import registry and settings |

## Key types

- `EDITOR`: the `ApplicationPlugin` named `acacia-editor`; a failed
  install is reported to the launcher as the start's failure and fails
  the app.
- `Opening`: what the command line asks for, with the `EditorPresence`
  that holds the project's lock; the session takes the presence over.
- `EditorStartup`: the editor's `StartupReport`, a resource. Service
  construction and extension startup report the Packages to Layout steps
  through it, and `install` reports Window.
- `SurfaceSources`: where the UI samples each surface's frames, as the
  World View that renders it publishes them.
- `EditorArgsError`, `OpeningError`, `ControlInstallError`,
  `EditorServicesCreateError`, `EditorUIDocumentError`,
  `TearoffWorkloadError`: error enums for CLI argument parsing, taking
  the project, control endpoint installation, service creation, editor UI
  document loading, and tearoff benchmark workloads.

## Invariants and decisions

1. The session lives on the session thread; the app holds a `SessionHandle` and stops the thread
   in a shutdown hook.
2. The editor draws only the windows that changed: the session thread wakes it for an update through the
   `FrameDemand` waker, the UI asks for windows it changed, `surfaces` for those showing a new picture.
3. Viewports render on the device the window presents with, so the UI
   samples their frames without leaving the GPU. An editor that links no
   World View, or opens a project without `acacia-rendering`, registers
   no World Views and shows no rendered frames.
4. Editor UI documents are compiled by the project import and left out of player builds.
5. A failed floating window returns its panel to the dock before the failure is reported.
6. No unsafe code: the crate forbids it.
7. Every windowed editor holds its project's lock, whoever started it:
   a second one fails before it opens anything, names the editor that has
   the project, and leaves that editor's startup report alone. One started
   without `ACACIA_EDITOR_STARTUP_DIR`, as from the command line, reports
   nothing; one whose report cannot open logs a warning and starts anyway.
   An editor whose project did not open lets go of the lock and says why in its window.
8. Asset tile thumbnails in `assets/ui/editor.html` take their height
   from `asset-thumbnail-h`, which follows the browser zoom; the Asset
   Preview panel's image and overlay take `asset-preview-x`, `-y`, `-w`
   and `-h` from the panel's own rectangle. The two share no binding.
9. The session thread gets UI events in `Update` (`forward_presentation`)
   and element positions once the frame settled (`forward_placements`,
   after `UI_POST_CURSOR_SET`). A window that stays still sends nothing.
   Editor code is handed a canvas once a document is mounted on it.

## Dependencies

- `acacia-editor-host`, `acacia-editor`, `acacia-editor-protocol`,
  `acacia-editor-manifest`, `acacia-editor-runtime`,
  `acacia-editor-shaders`, `acacia-editor-rs`, `acacia-runtime`,
  `acacia-app`, `acacia-window`, `acacia-ui`, `acacia-ui-ffi`,
  `acacia-ui-mount`, `acacia-import`, `rfd`, `opener`, `linkme`,
  `thiserror`; each package editor crate is optional.
- Dependents: `acacia-editor-integration`, and `acacia-audio-workspace-editor` in tests.

## Features

- The shell requests its own runtime audio codecs, convolution, input
  maps and parallel execution. The separate Play process uses its own
  feature selection.
- The node dependency requests `node-references` for editor content.
- `editor-package-<id>`, generated by `just packages sync --write`: links
  the package into the runtime, manifest, import and shader library,
  and its editor crates. `editor-package-acacia-editor` brings in the
  editor itself and `acacia-editor-ui`; the crate compiles to nothing
  without it.
- `benchmarks`: the `tearoff` bench and `tearoff_latency` example.
- `import-worker-fixtures`, which the `editor_ui`, `editor_perf` and `macos_menu_bar` tests and the
  `editor-perf` and `ui-spikes` examples require with `editor-package-acacia-editor`.

## Testing

- `src/tests/`: arguments, asset images, chrome, the editor driver, editor UI documents, native dialogs
  and windows, taking the project, session presentation, startup reporting and surfaces. Other crates'
  tests include the editor driver by path; it routes menu shortcuts with Control as the primary
  modifier on every host, so their results do not depend on the host.
- `tests/integration/`: play overlay, photometric exposure and texture sources.
- `tests/editor_ui/`: the `acacia-editor-ui` shell driven panel by panel in this editor, with
  `examples/ui_spikes/`; a binary apart from `integration`, as each builds the once-a-process editor registry from its
  own registrars. Its extension tests hold each C# plugin to its linked twin in `acacia-package-editor-fixture`, run
  on the driver's `linked_service_fixture_with`. `tests/macos_menu_bar.rs` routes Cmd+K as the macOS menu bar does and
  checks the palette's open state; only `ui-mac.editor-menu-bar` runs it. `examples/editor_perf/` is the editor-perf
  harness (frame, phase and per-system timings and UI counters); its checks in `examples/editor_perf/tests.rs` run as
  the `editor_perf` test, where Orbit starts and releases a viewport drag while the settled UI counters stay at zero.
  `build.rs` exports `acacia_*` from Linux test executables, for the editor code they load.
- Steps: `breadth.acacia-editor-app`, `breadth.acacia-editor-app.lib`, `breadth.acacia-editor-app.viewport`,
  `breadth.acacia-editor-app.editor-ui`, `fast.editor-app-tests`, `fast.editor-app-ui-tests`,
  `gpu.editor-perf`, `gpu.shell-viewport-model`, `isolation.editor-shell-default-check`,
  `isolation.editor-shell-render-check`, `release.editor-shell-build`, `ui-mac.editor-menu-bar`,
  `viewport.reload-model`, `viewport.command-surface`, `viewport.render-readback`,
  `viewport.resize-readback`, `formal.reachability.benchmark-workloads`.

## Entry points

- The bundle's `acacia-editor-app` executable, which takes one project path and `--serve` or `--serve=<path>`.
- `register`, which tests and examples call to build the editor's registry entries.
- The `editor-perf`, `ui-spikes` and `tearoff_latency` examples.
