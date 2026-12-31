# acacia-ui-editor

The UI package's editor half: authoring UI documents and stylesheets in
place, the visual designer, the document preview, World View hooks, the
Play mirror of runtime canvases, and the UI Live Debugger.

Package: `acacia-ui`. Zone: tooling.

## Responsibilities

- Reads a UI document through the compiler's source tree and edits it
  with source-preserving splices, journaled for undo and redo.
- Edits standalone CSS assets and a document's stylesheet fields, with
  style controls taken from the `acacia-ui-style` registry.
- Declares the UI routes, asset inspector rows, asset structure outline
  and the `acacia-ui` host operations behind them.
- Maps designer coordinates, handles, reorder targets and drags into
  document rewrites, and hosts the designer canvas in the editor shell.
- Adds the UI plugin (targeting `ldr` when a composite stage is linked or
  `FRAME_TARGET_GRAPH_OUTPUT` otherwise), canvas guides, element picking
  and highlight and the UI document preview to the World View.
- Mirrors play-session canvases to the Game View and loads their
  documents at Play entry.
- Shows live Play UI trees, geometry and computed styles in a managed
  window over the Play inspection routes.

## Layout

| Module | Responsibility |
|---|---|
| `src/ui_document.rs`, `src/ui_document/` | outline, authoring manifest, element and style edits, templates |
| `src/ui_document/html_spans.rs` | what an edit means, by `acacia-id` |
| `src/ui_document/rewrite.rs`, `src/ui_document/rewrite/` | byte-span splices of authored markup |
| `src/ui_document/authoring_ids.rs` | `add_missing_authoring_ids` |
| `src/ui_style_properties.rs` | the authorable style properties, from the engine |
| `src/designer.rs`, `src/designer/` | `StageTransform`, `DesignerController`, `DesignerCommit` |
| `src/routes.rs` | the `UIRoute` route group |
| `src/host.rs`, `src/registration.rs` | host operations, inspector rows and field edits |
| `src/project.rs`, `src/project/` | journaled document and CSS edits, `create_ui_document_asset` (one undo step) |
| `src/session.rs`, `src/session/` | `UIEditing`, `CssEditing`, Play inspection session |
| `src/presentation.rs`, `src/presentation/` | asset inspector, asset structure, preview, viewport |
| `src/authoring_source.rs` | locating document and stylesheet sources (`AuthoringSourceError`, `LinkedStylesheetError`) |
| `src/shell.rs`, `src/shell/` | the Game UI shell panel and the designer canvas hook |
| `src/world_view.rs`, `src/world_view/` | World View assets (canvases mount again when nodes move in place), guides, picking, highlight, stages |
| `src/play.rs` | the `PlayUIProvider` for UI canvases, handing back each document whose import does not decode as a failed load |
| `src/live_debugger/`, `editor-assets/` | Live Debugger model (`LiveDebuggerError`) and window, its page |

## Key types

- `UIEditing` / `CssEditing`: the session's document and stylesheet
  edits.
- `UIRoute`: every UI editor route with its API name and requirements.
- `DesignerController` and `DesignerCommit`: a designer gesture and the
  rewrite it ends in.
- `StageTransform`: window, host and canvas coordinate mapping.

## Invariants and decisions

1. The editor keeps no model of a UI document: it reads the compiler's
   source tree and edits the file. Everything outside a touched span
   survives byte for byte.
2. Every rewrite is accepted only if the result still compiles against
   the authoring manifest. `authoring_manifest` assembles the same
   `acacia-ui-authoring` selection the import uses, so the editor
   accepts exactly what the project imports.
3. Meaning and bytes are split: `src/ui_document/html_spans.rs` decides
   what an edit means; the rewriter performs splices and never consults
   the compiler.
4. Authoring identity is added by inserting `acacia-id` before an
   open tag ends, never by rewriting the element.
5. The editor keeps no property list: style controls and keywords come
   from the `acacia-ui-style` registry, and a property the engine does
   not implement resolves to nothing.
6. Host operations other than a standalone CSS edit refuse projects
   without the `acacia-ui` engine package. Routes live only in
   `src/routes.rs`, which
   `crates/acacia-editor-protocol/tests/integration/registry_architecture.rs`
   holds as a registry path.
7. The selection outline reaches the runtime only as the
   `UIDebugHighlight` resource; the runtime has no selected element.
8. The Live Debugger and Play inspection speak only through the generic
   Play inspection routes.
9. Canvas guides and the selection outline take their colors from
   `WorldViewInfo::palette`: the guide color, the accent for every canvas
   of the selection (`WorldViewContext::is_selected`), and the accent for
   the outline.
10. The style rows and style edits weigh a document's `<style>` blocks
    and linked stylesheets in tree order (`in_cascade_order`), as the
    runtime cascades them, so an edit lands in the source that wins.
    Both use the same selector specificity counts and split `class` on
    ASCII whitespace, as the compiler does.
11. The designer canvas leaves a switch to another document to the canvas
    sync, which unmounts the old one and mounts the new one; a new
    revision of the previewed document replaces it in place, as a hot
    reload does. Linked stylesheets go to the instance showing it.

## Dependencies

- `acacia-ui-compiler` (with `authoring`), `acacia-ui-authoring`,
  `acacia-ui-style`, `acacia-ui-api`, `acacia-editor-protocol`,
  `acacia-binary`, `acacia-core`, `acacia-node`; `linkme`, `quick-xml`,
  `serde_json`, `thiserror`, `uuid`.
- Optional, by feature: `acacia-editor`, `acacia-editor-host`,
  `acacia-editor-theme`, `acacia-editor-ui`, `acacia-editor-rs`,
  `acacia-editor-play`, `acacia-editor-runtime`, `acacia-import`,
  `acacia-inspection`, `acacia-project`, `acacia-ui`, `acacia-ui-mount`,
  `acacia-ui-core`, `acacia-ui-paint`, `acacia-render`
  and others.
- Dependents: `acacia-editor-app`, `acacia-editor-cli` and
  `acacia-play-child`, all optional.

## Features

- `host`: routes, inspector, journaled edits, preview and the Live
  Debugger.
- `shell`: the shell panel, designer canvas and compiled
  `editor-assets/`; implies `host`.
- `world-view`: the World View plugin, guides, picking, highlight and
  viewport preview; implies `host`.
- `rendering2d`: the Camera2D and World2D preview canvases and 2D
  guides; implies `world-view`.
- `runtime`: the Play canvas mirror and document loading.
- Turned on by the `editor-package-acacia-ui` features of
  `acacia-editor-app` (`host`, `shell`, `world-view`),
  `acacia-editor-cli` (`host`, `world-view`) and `acacia-play-child`
  (`runtime`); and by the `editor-package-acacia-rendering2d` features
  of the app and CLI (`rendering2d`).

## Testing

- `src/tests/`: document rewrites and identities, style edits,
  designer, presentation panels and viewport, shell panel and designer,
  play document hydration, session history, host routes, Live Debugger
  model and window, and World View.
- `tests/integration/`: `hud_corpus_round_trip.rs` (seeded splice round
  trip over `ACACIA_UI_CORPUS`) and `runtime_ui.rs` (`runtime`, live Play
  UI document hydration and refresh, on the adapter under test).
- Steps: `breadth.acacia-ui-editor`, with all five features, the
  `import-worker-managed-editor` fixture and the `dotnet-toolchain`
  capability; and `gpu.runtime-ui`, which runs `runtime_ui.rs` on any GPU
  adapter.

## Entry points

- `register`, called from the `package_editors.rs` of
  `acacia-editor-app`, `acacia-editor-cli` and `acacia-play-child`.
- The shell panel and designer hook, linked into the shell's
  `SHELL_PANELS`, `ASSET_CREATE_ITEMS` and `SHELL_WORLD_HOOKS` slices.
