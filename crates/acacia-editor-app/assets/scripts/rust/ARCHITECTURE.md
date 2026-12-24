# acacia-editor-ui

The editor shell script: the `EditorShell` Rust script on the editor
world's canvas that reads the session snapshot and the UI presentation
each frame, draws every editor panel into the shell document, and turns
UI actions into session commands.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Reads and writes the shell document's elements and each panel's own
  elements through `acacia_ui_mount::dom::Document` and `UICollectionRows`,
  and receives DOM `UIEvent`s through root capture listeners.
- Lays out the dock: reflows each window's tree to its bounds, handles tab
  drags and floating windows through `EditorDock`. Tabs mark the focused
  panel and whether Play runs.
- Presents the hierarchy, inspector, asset browser and preview, activity
  log, build, profiler, notifications, menus and project panels. The
  hierarchy's role switch dims what a server or a client would not load.
  The Console tells the games of Play apart once there are several.
- Shows one game of Play in every panel, the one the session has focused. Tabs over the Game View,
  the Hierarchy's picker (in place of the role switch during Play) and two shortcuts move that
  focus; the Inspector names the game a node is of.
- Offers the plans Play can start, and the numbers of a chosen preset, in
  the menu beside Play, hidden while "Client" is all a project offers.
- Presents the top bar: the project switcher (recent projects, create,
  open, Return to Launcher; opened through `WindowMenus::open_context` on
  native-menu hosts and as the authored popup elsewhere), the project name
  and the EDIT, PLAY or PAUSED mode badge. Return to Launcher raises
  `PlatformRequest::ReturnToLauncher` for the app.
- Runs the command palette, opened with Cmd+K or Ctrl+K: a modal search
  over commands, dock panels, world nodes and assets.
- Scrubs inspector scalar labels and vector or color axis badges with the
  pointer (committing one undoable `Draft` on release), uses `<select>` for
  finite single-choice enums, edits and attaches components across
  multi-node selections, and offers the inspector's More menu (lock, debug,
  add component).
- Runs viewport and Game View input, toolbars, overlays and cursors,
  publishing surfaces as `EditorSurfaces`, and mounts documents from
  managed and Rust editor code as dock windows, viewport overlays and
  inspector settings pages.
- Sends route (including the build panel's `Acacia.Project.Build`), inspector,
  asset structure, selection and Play commands through `SessionHandle`, and
  hosts package panels (`SHELL_PANELS`) and asset creation items
  (`ASSET_CREATE_ITEMS`).

## Layout

| Module | Responsibility |
|---|---|
| crate root | `EditorShell` and its `Update` |
| `presentation`, `follow_up`, `ui_event` | Presentation helpers, follow-up frames, and `UIEvent` payload extractors |
| `dock`, `shell_dock` | `EditorDock`, the dock view in `src/dock/view.rs` |
| `hierarchy`, `tree_drag`, `tree_input`, `rename` | Hierarchy rows, drag and drop, keyboard and rename |
| `inspector`, `component_guis`, `component_icons` | Inspector rows, drafts, pickers, menus, pointer scrubbing (`src/inspector/scrub.rs`) and component editor GUIs |
| `command_palette` | `CommandPalette` and the `PaletteTarget` it runs |
| `asset_browser`, `asset_actions`, `asset_drag`, `asset_preview`, `asset_structure` | Asset panels and their actions |
| `viewport` | Viewport and Game View pointer, keyboard, text input, toolbar and overlays |
| `play_games` | The running games of Play: which has the focus, which is next to it, and moving there |
| `menus`, `play_plans`, `native_context`, `shell_keys`, `key_claims`, `extension_keys` | Menus and the project switcher, the menu of Play's plans (`PlanMenu`), context menus and key routing |
| `panels`, `shell_packages`, `managed_windows`, `ui_designer` | Package panels, managed editor documents, the UI designer canvas |
| `authoring`, `workflow`, `surfaces`, `thumbnails`, `platform`, `profiler`, `game_text` | The resources shared with the editor app |
| `shell_field`, `list_field`, `reference_field`, `slider`, `combo`, `wheel` | Reusable controls package shells use too |

## Key types

- `EditorShell`: the `#[script]` that holds every panel's state and
  declares the resources it reads and writes.
- `ShellPanel`: a package's panel; `ShellPanelProvider` makes one per
  package.
- `EditorSurfaces`: the surfaces the shell laid out, their sizes and
  kinds, and what the Game View camera reported.
- `CommandPalette`: the palette's query, catalog and selection; it
  resolves to a `PaletteTarget` (a command, panel, node or asset) that
  the shell runs.
- `ShellActionError`, `WindowDocumentLoadError`: error enums for shell
  panel/action handlers (`ShellPanel`, `ReferenceTarget`, command and
  input handlers) and managed editor UI document loading (`WINDOW_FRONTENDS`).

## Invariants and decisions

1. The shell reaches the session only through `SessionHandle`, whose
   calls run on the session thread; it owns no session state.
2. The document stays hidden until it is laid out for its window, so a
   window never opens on unfilled markup.
3. Package panels run in package order, so link order never shows, and
   each answers only for its own elements, popups and actions.
4. Keys are taken in a fixed order: a menu shortcut, then an open popup,
   then the editor's shortcut scope, then the focused panel. Declared
   chords claim their keys first.
5. An editor field has the keyboard only while the UI claims the window's text input; a focused Game
   View may claim it for the game and sends key-produced text with its press. During Play, its key
   listener cancels editor UI defaults so navigation cannot steal focus from the game. The two
   chords that show another game never reach one. Between two games nothing claims the text input for
   a frame, which ends what a person composes.
6. A command that changed nothing is not reported as a failure.
7. No unsafe code: the crate forbids it.
8. Menu commands wait while the command palette, a dialog, the project creation form or the
   component picker is open. New Project and the command palette open as unanchored modal
   `<dialog closedby="any">` popups with styled `::backdrop` so Escape and outside clicks dismiss
   them through the engine, and a frame whose modal dialog or picker was open at the start of the
   frame does not forward keys to the editor's shortcut scope.
9. A click that closes a menu by clicking away does nothing else, unless
   it lands on a menu bar trigger.
10. Continuous presentation values — dock and panel geometry, popup sizes, color swatch channels,
    component-GUI heights, profiler bars and span indents, asset browser/preview geometry, tree
    depths (`--depth`) and inspector foldout depths (`--foldout-depth`) — are published as numeric
    bindings or collection fields bound with `acacia-bind-style`; range inputs and task `<progress>`
    elements bind their numeric values directly with `acacia-bind-value`; finite states and pointer
    cursors use classes.
11. `AssetDrag` checks each drag source tile directly against the live
    `Document` and cancels a drag whose source element is gone or hidden.
12. A canvas of a document editor code presents leaves a switch to another document to the canvas
    sync, which unmounts the old one and mounts the new one; a new revision of its document replaces
    it in place, as a hot reload does.

## Dependencies

- `acacia-editor-host`, `acacia-editor`, `acacia-editor-protocol`,
  `acacia-editor-theme`, `acacia-editor-shaders`, `acacia-script-rs`,
  `acacia-ui-mount`, `acacia-ui-style`, `acacia-ui-api`,
  `acacia-ui-controls`, `acacia-window`, `acacia-app`, `acacia-curve`,
  `acacia-profiler`, `linkme`, `thiserror`.
- Dependents: `acacia-editor-app`, the package editor crates that add
  shell panels (`acacia-graph-editor`, `acacia-ui-editor`,
  `acacia-timeline-editor`, `acacia-animation3d-editor`,
  `acacia-audio-workspace-editor`).

## Testing

- `tests/integration.rs` with `tests/editor/`: the shell driven through a test host, panel by panel.
- `src/tests/play_presets.rs`: a preset's numbers, in the library's tests because a registered
  preset shows in every test of its process.
- The editor driver these tests share routes menu shortcuts with Control as the primary modifier on
  every host; `tests/macos_menu_bar.rs` routes Cmd+K as the macOS menu bar does and checks the
  palette dialog's open state. Only `ui-mac.editor-menu-bar` runs it.
- `examples/editor_perf/`: the editor-perf harness; its checks in
  `examples/editor_perf/tests.rs` run as the `editor_perf` test. Orbit
  starts and releases a viewport drag while the settled UI counters stay at zero.
- Steps: `breadth.acacia-editor-ui`, `breadth.acacia-editor-ui.doc`,
  `breadth.acacia-editor-ui.integration`, `fast.editor-ui-tests`,
  `ui-mac.editor-menu-bar`, `gpu.editor-perf`,
  `formal.reachability.benchmark-workloads`.

## Entry points

- `acacia_editor_ui::EditorShell`, named in the editor world's node
  scripts.
- The `editor-perf` and `ui-spikes` examples.
