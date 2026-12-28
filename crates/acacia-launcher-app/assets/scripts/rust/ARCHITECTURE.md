# acacia-launcher-ui

The launcher's native UI script: it turns the launcher document's actions,
keys and menus into `LauncherState` changes and publishes the state back
to the document's bindings and collections.

Package: `acacia-editor`. Zone: tooling.

## Responsibilities

- Holds the launcher's UI state (`LauncherState`): the controller from
  `acacia-launcher`, the engine build the launcher came from, the open
  tab, form inputs, status line, notices, and the folder and delete
  requests waiting for a native dialog.
- Maps the named commands in `COMMANDS` and the text and select edits to
  state changes in the `LauncherShell` script.
- Handles the keys the markup cannot name, and the inspector's More menu
  and the project context menu, as native `WindowMenus` or an authored
  popup.
- Rebuilds the bindings and collections of the top bar, notices, project
  list, inspector, opening progress, project creation sheet and settings
  from the state when it changes.
- Leaves native dialogs to the host application: it only raises
  `folder_request` and `delete_request` and takes the answers through
  `folder_result` and `delete_result`.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `LauncherShell`, the `#[script]` that binds DOM capture listeners on `document.root` for `UIEvent` delivery, reads and writes its mounted UI through `Document`, reads the window and its `TextInputClaims`, and writes `UITextEditQueue`, `WindowCommands` and `WindowMenus` |
| `app_menu` | Builds the native application, Edit, and Window menus, Edit enabled while the UI claims the window's text input, and maps Edit commands to `UITextEditQueue` text edits |
| `state` | `LauncherState`, `RenameDialogState`, `Tab`, `FolderTarget`, `DeleteRequest`, and the state changes the commands make |
| `commands` | `COMMANDS` and `dispatch`: each authored action and field edit applied to the state |
| `keys` | `Keys`: project creation on the platform accelerator, delete or accelerator-Backspace on the selection, Escape in the filter, the list arrows and Enter, and focus that selects the row it lands on |
| `menu` | `Menu`: the More and context menus, native or authored |
| `view` | `View::from_state`, built one region at a time (`top_bar`, `notices`, `projects`, `inspector`, `progress`, `new_project`, `rename_project`, `settings`), and `publish` |

## Key types

- `LauncherState`: a `Resource` the host exposes to native scripts. Every
  change bumps `revision`. `tell` and `tell_project` add a notice across
  the top of the project list or on one project.
- `LauncherShell`: finds its document on its canvas, applies the action
  events it has not seen, opens and closes the unanchored modal New
  Project and Rename Project `<dialog closedby="any">` sheets through
  `show_modal` and `close` (with `::backdrop` light-dismissal), and
  publishes a `View` when the document or the revision differs from the
  last one published. Inspector and Settings subpanels use native
  `<details>`/`<summary>` foldouts.
- `DeleteRequest`: the project a delete dialog asks about, its message,
  and whether it offers Remove from List, Move to Trash or both.
- `FolderTarget`: what the folder picker chooses for: the projects
  folder, the packages folder, a project to import, or a missing
  project's folder.

## Flow

The UI dispatches `UIEvent`s to `LauncherShell`'s root capture listeners,
which queue them for the frame's `Update`. `LauncherShell` first calls
`LauncherState::poll`, which turns the controller's `EditorNews` into
status text and project notices, and bumps the revision when a start
moves on, ends or exits, and each second of one under way. A window that
regains focus rescans the projects. The shell then hands each queued
event to `keys`, `menu` and `commands::dispatch`, applies the key
presses, opens a native context menu when one is asked for, and hands
copied text to the window clipboard. `open-editor` calls
`LauncherController::open`, which follows the start on its own thread
and wakes the waker given to `with_waker`, so progress shows without
input.

## Invariants and decisions

1. Root capture listeners are rebound whenever the mounted document instance or
   generation changes, and queued events are drained once per `Update`.
2. A reloaded document gets a full publish; the collection rows are
   cleared when the document instance or generation changes.
3. Only one folder and one delete dialog are requested at a time
   (`folder_open`, `delete_open`).
4. A delete answer acts on the project the request named, whichever is
   selected by then, and reports a project that left the list or a folder
   that went while the dialog was open.
5. Redrawing the project list resets the projects folder field to the
   project root. The packages folder field keeps what was typed until
   Apply or a browse puts the folder in use back.
6. The status line only confirms. A start that went wrong stays on its
   row and in its panel, and an editor crash becomes the project's
   notice.
7. Startup progress segments bind `--segment-weight` through
   `acacia-bind-style` from each segment's numeric `weight` field rather
   than weight classes.
8. The projects and packages folder rows of Settings share one check
   (`root_field` in `view::settings`). Only the packages folder in use may
   be missing, since the first package made there makes it; the project
   list is read from the projects folder.

## Dependencies

- `acacia-launcher`, `acacia-core`, `acacia-editor-protocol`
  (`unix_now_ms`), `acacia-engine-identity` (`EngineBuildIdentity`),
  `acacia-window` (input frames, menus, clipboard, text input claims),
  `acacia-script-rs`, `acacia-ui-mount`, `acacia-ui-api`.
- Dependent: `acacia-launcher-app`, which loads it as the `launcher-ui`
  native plugin.

## Testing

- `src/tests/view/`: the `inspector`, `new_project`, `projects` and
  `settings` regions built from state.
- `tests/integration.rs`: a fixture app that compiles the launcher
  document from `crates/acacia-launcher-app/assets/ui`, mounts it, and
  drives the script on a temporary `LauncherStore::at` root with a fixed
  `EngineBuildIdentity`.
- `tests/launcher/delete.rs`, `tests/launcher/parity.rs`: delete answers,
  form warnings, project cards and root field behaviour.
- `tests/launcher/`: the project list (`projects`), the inspector's
  checks, keys, notices, the project creation sheet, settings and the engine
  build, and a start's progress reported by an in-process `StartupReport`
  beside the project lock the test holds (`progress`).
- `tests/launcher/framework.rs`: an `acacia_test` script test that
  creates a project through clicks and typed input.
- Steps: `breadth.acacia-launcher-ui`, `fast.launcher-ui-tests`.

## Entry points

- `LauncherShell`, attached to the launcher canvas in the startup world.
- `LauncherState::new` and `with_waker`, called by the host application.
