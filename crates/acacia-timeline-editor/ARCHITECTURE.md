# acacia-timeline-editor

The editor side of the `acacia-timeline` package: timeline documents, the
edits that author their tracks, clips, keys and markers, the scrub preview
in the scene, and with `shell` the Timeline panel itself, which also
hosts the tween view of `acacia-tweening-editor`.

Package: `acacia-timeline`. Zone: tooling.

## Responsibilities

- Creates and edits timeline assets: `.acaciadata` documents with the
  `TimelineAsset` type header and schema `acacia.timeline`, the shape
  the C# `TimelineTomlLoader` reads, across the supported built-in
  track set (`Transform3D*`, `Transform2D*`, `AnimationOverride`,
  `Activation`, `Audio`, `MethodCall`, `Control`, `NestedTimeline`,
  `CameraCut`, `CameraBlend`, `Playable`).
- Holds, as data, what the runtime loader accepts of each track type,
  keeps retired track spellings (`UiProperty`) reserved and non-editable
  with a source diagnostic while leaving the source intact for repair, and
  lets other package editors add track types through
  `register_timeline_track`.
- Gives the editor the timeline asset kind, the Timeline panel view, the
  asset browser entry and create route, and the scrub preview.
- With `shell`, draws the Timeline panel: ruler, lanes, clip and key
  drags, the details of the selection, and the tween controls.

## Layout

| Module | Responsibility |
|---|---|
| `project` | `create_timeline_asset` and the journaled document edits; `TimelineTrackDescriptor`, `TimelineTrackError` and `register_timeline_track` in `src/project/descriptor.rs`; `BUILTIN_TRACK_TYPES` and the per-type field schema in `src/project/schema.rs`; keys, fields, default clips, the panel view and sampling for the preview |
| `session` | `TimelineEditing`, `TimelineGestures`, `TimelineKeys` and `TimelineScrub` on `EditorSession`; registers the panel file fact, `NEW_TIMELINE` and the `TIMELINE_PREVIEW` scene preview |
| `shell` (private, with `shell`) | `Timeline`, a `ShellPanel` added to `SHELL_PANELS` through `linkme`; `src/shell/details.rs` for the selection's fields, `src/shell/tween.rs` for the tween view |

## Key types

- `TimelineTrackDescriptor`: what a track type adds to every timeline: a
  clip's starting payload, payload edits, inspector rows and an optional
  sample for the scrub.
- `TimelineFieldTarget`: what a field row of the panel names.
- `Timeline`: the shell panel's state: open captures (scrub, span or key
  drag), the details, the tween controls and the last shown preview.

## Flow

1. The panel file fact parses the selected timeline into a
   `TimelinePanelView`; the shell draws it.
2. A drag previews in the session without writing; committing it makes one
   journaled edit, and cancelling it leaves the source as it was.
3. A scrub opens a `TimelinePreview` through the session's preview hooks:
   `preview_timeline_scene` serializes the authoring scene and overlays
   the timeline sampled at the playhead.
4. Stopping the scrub, Play, closing the document or leaving the subject
   tears the preview down; a reimport of the same asset keeps its time.

## Invariants and decisions

1. Every structural edit goes through `edit_timeline_document_journaled`,
   which refuses an asset without the timeline type header or containing
   a retired `UiProperty` track, leaving the source untouched for repair.
   Edits use `toml_edit`, so the rest of the source stays as authored.
2. A field the runtime loader does not read cannot be authored: the panel
   fields, key commands and default clips all read the schema table.
3. A track type has one descriptor, and neither a keyed built-in type nor
   the retired `UiProperty` spelling can be registered.
4. The scrub preview never writes the source or the authoring scene. A
   sampled value moves only a node whose name is unique in the scene and
   which already carries that transform.
5. A tween selection previews through `TweenPreviewing`, not as a timeline.
6. Times are finite and nonnegative, and a clip duration is positive.

## Dependencies

- `acacia-tweening-editor`, `acacia-editor`, `acacia-editor-protocol`,
  `acacia-import`, `acacia-node` and `acacia-binary` (`authoring`),
  `acacia-curve`, `acacia-ui-controls`, `acacia-core`, `toml_edit`,
  `linkme`.
- `shell` adds `acacia-editor-host`, `acacia-editor-theme`,
  `acacia-editor-ui`, `acacia-ui-script`, `acacia-ui-mount`,
  `acacia-ui-api`, `acacia-window`, and turns on
  `acacia-tweening-editor/host`.
- Dev: `acacia-paths`, for the shared editor driver the integration tests
  include, which finds the editor UI under the engine source root.
- Dependents: `acacia-editor-app` (with `shell`), `acacia-editor-cli`,
  `acacia-audio-media-editor` (registers its audio track) and
  `acacia-audio-workspace-editor`.

## Features

- `shell`: the Timeline panel in the editor shell, which the editor app
  links.

## Testing

- `src/tests/project/`: document round trips, track and clip structure,
  keys, sampling and reimport history; `src/tests/project_sampling.rs`:
  clip blend weights outside a clip. `src/tests/session/`: authoring,
  gestures, asset history, the preview, and a golden document per track
  type that the managed tests load. `src/tests/shell.rs` and
  `src/tests/shell_tween.rs` (with `shell`): panel bounds clamping,
  published pixel coordinates, and tween cancellation.
- `tests/integration/main.rs` (needs `shell`): the mounted panel with
  toolbar and clip gestures on source history, drags across focus and
  reload, keys and markers, a registered track type, non-timeline asset
  rejection (`timeline_rendering`), and the tween view.
  `build.rs` exports the `acacia_*` symbols of Linux test binaries for
  the managed editor windows.
- Steps: `breadth.acacia-timeline-editor` (feature `shell`);
  `animation.assets.save-reopen.timeline`,
  `animation.assets.reimport.timeline`,
  `animation.transactions.key.timeline` and
  `animation.transactions.drag` run its tests by exact name;
  `isolation.editor-host-ui-lint` lints it without `shell`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and `crates/acacia-editor-cli/src/package_editors.rs`.
- `register_timeline_track`, called from
  `crates/acacia-audio-media-editor/src/timeline/mod.rs`.
- The `Timeline` shell panel, linked into `SHELL_PANELS`.
