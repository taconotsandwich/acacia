# acacia-tweening-editor

The editor side of the `acacia-tweening` package: tween documents, their
clip edits and inspector rows, the Timeline panel's tween view, and the
scene preview of a tween, all registered with the editor through
`register`.

Package: `acacia-tweening`. Zone: tooling.

## Responsibilities

- Creates and edits `.tween.json` assets: the runtime's symbolic clip
  format, saved as an ordinary text asset in the project's tweens folder.
- Gives the tween asset kind its inspector rows (field keys `tween:`) and
  the Timeline panel its `TimelinePanelView` of the selected tween.
- Keeps the preview bindings (which node and property each target drives)
  in the session, and with `host` draws a tween sampled at a time in the
  World View.
- Holds no Timeline panel UI: `acacia-timeline-editor` draws the panel and
  calls `TweenControls`, `TweenPreviewing` and `tween_preview::frame::preview`.

## Layout

| Module | Responsibility |
|---|---|
| `project` | `create_tween_asset`, `tween_insert_clip`, `tween_remove_clip`, `tween_move_clip`, `tween_set_field`, `tween_compose`; `TweenDocument` in `src/project/document.rs`, inspector rows in `src/project/inspector.rs`, the Timeline view in `src/project/view.rs`; registers the `TWEEN_ASSETS` asset kind |
| `session` | `TweenEditing`, `TweenControls` and `TweenPreviewing` on `EditorSession`; registers the Timeline panel file fact, the `NEW_TWEEN` asset browser entry and the `tween-preview:` rows |
| `tween_preview` | `TweenPreviewBinding` and `TweenPreviewTarget`; `bindings` (`resolve_bindings`, `TweenPreviewAdapter`); `frame` with `host` (`TweenFramePreview`, `preview`, `show`) |

## Key types

- `TweenDocument`: the editor's view of the clip format; each mutation is
  checked by `TweenClip` before the asset rewrite commits it.
- `TweenPreviewBinding`: a target name bound to a node id and a
  `TweenPreviewTarget` (transform, component field, camera, audio,
  material or UI property).
- `TweenPreviewAdapter`: a package's binding of the targets its engine
  crate owns: camera, audio voice, renderer material.
- `TweenFramePreview`: the World View `FrameOverride` that draws the clip
  sampled at one position.

## Flow

1. The panel file fact reads the selected `.tween.json` into a
   `TimelinePanelView` with a revision, and adds the preview rows to the
   inspector.
2. `tween_preview_request` returns the clip and its bindings only outside
   play mode, at the same revision, with every target bound.
3. `preview` hands `show` to the `RenderCoordinator`; `show` resolves the
   bindings against the World View's world and sets a `TweenFramePreview`
   as its frame override.
4. Each frame, `TweenFramePreview::render` runs the update half, samples
   the clip, runs the render half, then restores the authored values.

## Invariants and decisions

1. Every clip edit is one journaled rewrite with `OnImportFailure::Revert`:
   a source that fails to import is put back and the edit fails. An edit
   that changes no value leaves the file's bytes as they were.
2. Only a `.tween.json` source is editable; another asset fails with
   `NotEditableAsset`.
3. Preview bindings live in the session (`TweenPreviewBindings`, keyed by
   asset and target name) and are never written to the clip.
4. Panel gestures and preview requests are checked against the published
   view (its revision, or a clip it lists); a stale one fails instead of
   editing or showing a changed tween.
5. Update systems never see the preview sample: it is applied after the
   update half and restored after the render half, also when rendering
   panics. An invalid request fails before it replaces the visible sample.
6. Targets owned by other packages resolve through the registered
   `TweenPreviewAdapter`s, so this crate links none of their engine crates.

## Dependencies

- `acacia-tween` (`ui`), `acacia-editor`, `acacia-editor-protocol`,
  `acacia-import`, `acacia-asset` (`authoring`), `acacia-curve`,
  `acacia-ecs`, `acacia-core`, `acacia-ui`, `acacia-ui-mount`,
  `acacia-ui-style`, `acacia-value`; `host` adds `acacia-editor-host`,
  `acacia-app`.
- Dependents: `acacia-editor-app` (with `host`), `acacia-editor-cli`,
  `acacia-timeline-editor` (with `host`), `acacia-rendering2d-editor`,
  `acacia-rendering3d-editor`, `acacia-audio-session-editor`,
  `acacia-acceptance`.

## Features

- `host`: the `tween_preview::frame` module and its World View dependencies.

## Testing

- `src/tests/` mirrors the modules: nested edits, undo of exact bytes,
  runtime validation of edits, inspector units and curves, lane widths,
  session-owned bindings, and frame samples restored after render or a
  render panic.
- `tests/integration/main.rs` (needs `host`): authored UI ids resolve to
  style bindings and restore.
- Steps: `breadth.acacia-tweening-editor` (feature `host`, with the
  import worker fixture).

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`,
  `crates/acacia-editor-cli/src/package_editors.rs` and
  `crates/acacia-acceptance/src/linked_packages.rs`.
- `TweenControls`, `TweenPreviewing` and `tween_preview::frame::preview`,
  used by `crates/acacia-timeline-editor/src/shell/tween.rs`.
- `TweenPreviewAdapter`, registered from
  `crates/acacia-rendering2d-editor/src/tween_preview.rs`,
  `crates/acacia-rendering3d-editor/src/tween_preview.rs` and
  `crates/acacia-audio-session-editor/src/tween_preview.rs`.
