# acacia-launcher-ui

The launcher's native UI script: it turns the launcher document's actions
into `LauncherState` changes and publishes the state back to the
document's bindings and collections.

Package: none. Zone: tooling.

## Responsibilities

- Holds the launcher's UI state (`LauncherState`): the controller from
  `acacia-launcher`, form inputs, status line, and the folder and delete
  requests waiting for a native dialog.
- Maps the named commands in `COMMANDS` and the text and select edits to
  state changes in the `LauncherShell` script.
- Rebuilds the bindings, project rows, package rows and template rows
  from the state when it changes.
- Leaves native dialogs to the host application: it only raises
  `folder_request` and `delete_request` and takes the answers through
  `folder_result` and `delete_result`.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `LauncherShell`, the `#[script]` that reads `UiActionEvent` and writes `UiPresentationCommands` |
| `state` | `LauncherState`, `FolderTarget`, `DeleteRequest`, and the command handlers |
| `presentation` | `View`: text, flag and key bindings and the `projects`, `packages` and `templates` collections |

## Key types

- `LauncherState`: a `Resource` the host exposes to native scripts. Every
  change bumps `revision`.
- `LauncherShell`: finds its document on its canvas, applies the action
  events it has not seen, and publishes a `View` when the document or the
  revision differs from the last one published.
- `DeleteRequest`: the project a delete dialog asks about, its message,
  and whether it offers Remove from List, Move to Trash or both.

## Flow

The UI raises a `UiActionEvent`. `LauncherShell` first calls
`LauncherState::poll`, which turns finished editor launches into status
text, then dispatches each unseen event by command name or authored
element id. `open-editor` passes a callback to `LauncherController::open`
that queues the `EditorStartup` and wakes the waker given to `with_waker`,
so the result shows without input.

## Invariants and decisions

1. Events are applied once: the script tracks the last action sequence.
2. A reloaded document gets a full publish; the collection rows are
   cleared when the document instance or generation changes.
3. Only one folder and one delete dialog are requested at a time
   (`folder_open`, `delete_open`).
4. A delete answer acts on the project the request named, whichever is
   selected by then, and reports a project that left the list or a folder
   that went while the dialog was open.
5. Redrawing the project list resets the root field to the project root.

## Dependencies

- `acacia-launcher`, `acacia-core`, `acacia-script-rs`, `acacia-ui-script`,
  `acacia-ui-core`, `acacia-ui-mount`, `acacia-ui-api`.
- Dependent: `acacia-launcher-app`, which loads it as the `launcher-ui`
  native plugin.

## Testing

- `tests/integration.rs`: a fixture app that compiles the launcher
  document from `crates/acacia-launcher-app/assets/ui`, mounts it, and
  drives the script on a temporary `LauncherStore::at` root.
- `tests/launcher/delete.rs`, `tests/launcher/parity.rs`: delete answers,
  form warnings, project cards and root field behaviour.
- `tests/launcher/framework.rs`: an `acacia_test` script test that
  creates a project through clicks and typed input.
- Steps: `breadth.acacia-launcher-ui`, `fast.launcher-ui-tests`.

## Entry points

- `LauncherShell`, attached to the launcher canvas in the startup world.
- `LauncherState::new` and `with_waker`, called by the host application.
