# acacia-tweening-editor

The editor side of the `acacia-tweening` package: tween documents, their
clip edits and inspector rows, the Timeline panel's tween view, and the
scene preview of a tween, all registered with the editor through
`register`.

Package: `acacia-tweening`. Zone: tooling.

## Responsibilities

- Creates (in one undo step) and edits `.tween.json` assets: the runtime's symbolic clip
  format, saved as an ordinary text asset in the project's tweens folder.
- Gives the tween asset kind its inspector rows (field keys `tween:`) and
  the Timeline panel its `TimelinePanelView` of the selected tween.
- Keeps the preview bindings (which node and property each target drives)
  in the session, and with `host` draws a tween sampled at a time in the
  World View.
- With `host`, draws the open tween's motion paths in the World View,
  turns a click on a key into a Timeline selection, and places the view's
  move gizmo on the selected key, whose drag is a clip edit.
- Holds no Timeline panel UI: `acacia-timeline-editor` draws the panel and
  calls `TweenControls`, `TweenPreviewing` and `tween_preview::frame::preview`.

## Layout

| Module | Responsibility |
|---|---|
| `project` | `create_tween_asset`, `tween_insert_clip`, `tween_remove_clip`, `tween_move_clip`, `tween_set_field`, `tween_compose`; `TweenDocument` in `src/project/document.rs`, inspector rows in `src/project/inspector.rs`, the Timeline view in `src/project/view.rs`; registers the `TWEEN_ASSETS` asset kind |
| `session` | `TweenEditing`, `TweenControls`, `TweenPreviewing` (`TweenPreviewRequestError`) on `EditorSession`; registers the Timeline panel file fact, the `NEW_TWEEN` asset browser entry and the `tween-preview:` rows |
| `motion_paths` | `TweenMotionView` and `MotionKey` (the open tween as the snapshot carries it); `gesture` (`MotionGesture`, `apply`); with `host`, `sampling` (paths and key frames) and `world_view` (the World View extension) |
| `tween_preview` | `TweenPreviewBinding` and `TweenPreviewTarget`; `bindings` (`resolve_bindings`, `TweenPreviewBindingError`, `TweenPreviewAdapter`); `frame` with `host` (`TweenFramePreview`, `TweenPreviewShowError`, `preview`, `show`) |

## Key types

- `TweenDocument`: the editor's view of the clip format; each mutation is
  checked by `TweenClip` before the asset rewrite commits it.
- `TweenPreviewBinding`: a target name bound to a node id and a
  `TweenPreviewTarget` (transform, component field, camera, audio or
  renderer material).
- `TweenPreviewAdapter`: a package's binding of the targets its engine
  crate owns: camera, audio voice, renderer material.
- `TweenFramePreview`: the World View `FrameOverride` that draws the clip
  sampled at one position.

- `TweenMotionView`: the open tween's clip, its bindings as the session
  holds them and its keys, projected into the snapshot's package views by
  the tween file fact.
- `MotionKey`: a vector clip's end value, placed on the path of the target
  the clip drives; the key's track and clip are the Timeline labels a
  click selects.
- `MotionGesture`: what a click or a drag finished, as the JSON the World
  View extension hands the session (`SelectKey`, `MoveKey`).
- `TweenMotionPaths`: the World View extension; it samples the view when
  the view or its bound nodes change, draws and hit-tests from that
  sample, and anchors the view's move gizmo on the selected key.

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
5. Motion paths: the host hands each published snapshot to the
   extension, which samples the clip through `TweenPreview` at
   `sample_count` times and reads each position target's node, and places
   each key through the node's parent `Frame`. A press on a key returns a
   `SelectKey` gesture. `gizmo_anchor` puts the view's move gizmo on the
   selected key; each drag moves the drawn key, and the release returns
   one `MoveKey`, which `apply` writes through `tween_set_field`.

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
7. A path has `max(32, ceil(64 * duration))` samples, taken from the
   clip's own evaluation, never from a second model of it. A clip that
   never ends, or that cannot bind in the scene, draws no paths.
8. A key edit is an ordinary clip edit: one journaled `/to` rewrite that
   undoes with the rest of the history, and a gesture made on a tween
   revision that has since changed fails instead of editing.
9. The extension draws only on the editor surface, in the palette and
   sizes of `acacia-editor-theme`'s `ViewportPalette` and tween path
   constants, scaled by the view's scale factor. It draws no handle: the
   host's move gizmo moves a key, and a 2D key's gizmo locks Z.

## Dependencies

- `acacia-tween` (`ui`), `acacia-editor`, `acacia-editor-protocol`,
  `acacia-import`, `acacia-asset` (`authoring`), `acacia-curve`,
  `acacia-ecs`, `acacia-core`, `acacia-ui-mount`,
  `acacia-value`; `host` adds `acacia-editor-host`, `acacia-editor-theme`
  and `acacia-app`.
- Dependents: `acacia-editor-app` (with `host`), `acacia-editor-cli`,
  `acacia-timeline-editor` (with `host`), `acacia-rendering2d-editor`,
  `acacia-rendering3d-editor` and `acacia-audio-session-editor`.

## Features

- `host`: the `tween_preview::frame` module and its World View dependencies.

## Testing

- `src/tests/` mirrors the modules: nested edits, undo of exact bytes,
  runtime validation of edits, inspector units and curves, lane widths,
  session-owned bindings, and frame samples restored after render or a
  render panic.
- `src/tests/motion_paths/`: the snapshot view, selection and undoable key
  moves on a real session, sample counts and frames, the extension's
  colors, sizes, hits and gizmo moves against a flat projection, and
  (`editing`) a session's tween drawn, selected and edited through the
  registered extension's gizmo hook and gesture provider (`host`).
- `tests/integration/main.rs` (needs `host`): transform preview bindings
  resolve, render sampled frames, and restore original values.
- Steps: `breadth.acacia-tweening-editor` (feature `host`, with the
  import worker fixture).

## Entry points

- `register`, which also adds the `ViewportGestureProvider` and, with
  `host`, the motion paths' `WorldViewExtensionProvider`; called from
  `crates/acacia-editor-app/src/package_editors.rs` and
  `crates/acacia-editor-cli/src/package_editors.rs`.
- `TweenControls`, `TweenPreviewing` and `tween_preview::frame::preview`,
  used by `crates/acacia-timeline-editor/src/shell/tween.rs`.
- `TweenPreviewAdapter`, registered from
  `crates/acacia-rendering2d-editor/src/tween_preview.rs`,
  `crates/acacia-rendering3d-editor/src/tween_preview.rs` and
  `crates/acacia-audio-session-editor/src/tween_preview.rs`.
