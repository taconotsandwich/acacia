# acacia-animation3d-editor

The editor side of the `acacia-animation3d` package: authoring of clips,
sprite frames, montages, motion databases, retarget maps, IK and pose
masks, their panel and viewport previews, the animation routes and the
inspection of running animators, all registered with the editor through
`register`.

Package: `acacia-animation3d`. Zone: tooling.

## Responsibilities

- Owns the animation session commands, project-file edits, panel text,
  viewport markers, shell panels and host routes of the animation package,
  so the editor itself knows nothing of animation.
- Owns the editor previews: clip sampling, graph pose previews, an
  animator preview with its own world and clock, and the sprite clip
  preview.
- Holds no runtime animation and no importer: sampling, evaluation and
  inspection call `acacia-animation-core` and `acacia-animation3d` (and
  `acacia-animation2d` for 2D sprites and 2D skeletal animators), and bakes
  go through the project's import.

## Layout

| Module | Responsibility |
|---|---|
| `authoring_draft` | `AssetDraft<D>` over a `DraftDocument`: saved and active document, undo and redo, revision |
| `montage_authoring`, `motion_database_authoring`, `retarget_authoring` | `MontageDocument`, `MotionDatabaseDocument`, `RetargetMapDocument`: parse, typed edits that keep the TOML layout, compile or validate, `check_saved_source`; each with a draft and preview submodule |
| `clip_preview`, `pose_preview`, `pose_layers`, `ik_authoring` | `ClipPreviewPlayer` (`ClipPreviewLoadError`) (one imported clip, sampled); `PoseGraphPreview` (a graph's imported artifact, run); the pose-layer stack and `PoseMaskEditor`; the IK panel's view of a graph node |
| `session` | The session traits implemented on `EditorSession`: `AnimationEditing`, `AnimationKeys`, `SpriteFrames`, `ClipPreviewing`, `MontageEditing`, `MotionDatabaseEditing`, `RetargetEditing`, `PosePreviewing`, `IKEditing`, `PoseMaskEditing`, `AnimatorPreviewing`, `AnimationInspecting`, `SpritePreviewing`; file facts and asset creation, one undo step per asset |
| `project` | Clip documents and their keys (3D clips, sprite clips, and with `animation2d` 2D skeletal clip dopesheet lanes and inspector rows), sprite frames, imported clips and editable copies, skeletons, montages, motion databases and retarget maps, read and written through the editor's project API |
| `presentation` | Panel text: clip preview rows, montage, motion database and retarget captions, skeleton structure, the sprite preview player, viewport markers |
| `routes`, `host` | `AnimationRoute` (`ROUTES`) and its `PackageRouteHandler` for the `acacia-animation3d` package |
| `shell`, `ragdoll_inspector` | The asset preview's skeleton panel, the `acacia.animation.RagdollMapping3D` component inspector (`editor-assets/ragdoll-mapping.html`, choosing bones by name through `Animation.SkeletonBones` and adding rows at weight `1.0`), and with `animation2d` the Animation panel |
| `animation`, `animation_inspector`, `graph_live` | `AnimationGraph3D` (`graph_schema` provider for `acacia.animation3d`); `AnimationInspector` window and `AnimationInspection` model (`editor-assets/animation-inspector.html`, compiled by `build.rs`); `GraphLiveAdapter` in `GRAPH_LIVE_ADAPTERS` (`graph`) |
| `world_view`, `imported_assets` | The World View app stage and asset hydration (a world with an animator or a skin is loaded again rather than moved); the imported-asset hydrator for worlds outside the World View |

## Key types

- `AssetDraft<D>`: the buffer every authoring draft edits; the montage,
  motion database and retarget documents are its `DraftDocument`s.
- `AnimationRoute`: the `Acacia.Editor.Session.Animation.*` routes:
  `SkeletonBones` (query reading a node's imported skeleton bones by
  name and parent), inspect, reveal an entry, and open, step, play a
  state in, interrupt and close a preview.
- `AnimationInspection`: one reading of running animators
  (`InspectedAnimator`, `InspectedSprite`) and the source it came from.
- `ClipPreviewPlayer`, `PoseGraphPreview`: the clip and graph previews.

## Flow

1. Shell panels and host routes call the session traits on
   `EditorSession`; `host` maps each `AnimationRoute` to one of them.
2. Edits go through the editor's edit context into `project`, which
   writes the source document; the commit is journaled and the snapshot
   published.
3. `presentation` reads the published snapshot and its extensions into
   panel rows, captions and viewport markers.

## Invariants and decisions

1. A clip preview owns no entity: it reports what a pose would do and
   drives nothing, so scrubbing cannot fire a tag or move a body.
2. A graph preview runs the graph's imported artifact, so it shows the
   last successful build, and a failed build leaves it running.
3. The animator preview owns a world and clock of its own that move only
   when stepped, and ends when its graph is replaced, the project
   switches, or Play starts or stops. A behavior graph is refused, since
   its leaves run managed code.
4. A reading that outlived its source is refused, and so is revealing a
   node of a graph revision the document has left.
5. An imported clip is read-only and belongs to its source file. Editing
   keys makes an editable copy the project owns; reimport never writes to
   it, and taking the source's keys again is an explicit, undoable
   refresh.
6. Document edits change only what they change, so untouched values keep
   their comments, and a write first checks the saved revision against
   the file (`ExternalSourceChange`).
7. The sprite preview plays a real `SpriteAnimator` under an owned playback
   in a world of its own, so its timing and results are the runtime's.
8. Commands name the selection or stamp they were made against; a stale
   one is discarded.
9. Every read of an imported output, by a preview, an inspection or an
   authoring check, reports one that does not decode to the editor state
   (`report_failed_load`), so it is imported again from source, and
   still fails as before.
10. Route arguments are read through the editor's `route_args`, so a
    channel or state its `StateTarget` cannot hold is refused, never
    saturated.

## Dependencies

- `acacia-animation-core`, `acacia-animation3d` (`runtime`),
  `acacia-editor-protocol`, `acacia-editor-play`, `acacia-inspection`,
  `acacia-app`, `acacia-ecs`, `acacia-core`, `acacia-binary`,
  `acacia-curve`; per feature `acacia-editor`, `acacia-asset`, `acacia-import`, `acacia-loader`,
  `acacia-paths` (the project-relative check a new retarget map's file
  passes), `acacia-graph-editor`, `acacia-graph`, `acacia-animation2d`,
  `acacia-editor-runtime`, `acacia-editor-host`, `acacia-editor-ui`,
  `acacia-editor-rs`, `acacia-script-rs`, `acacia-value`, and
  the `acacia-ui-mount`, `acacia-ui-api`,
  `acacia-ui-controls` crates; `acacia-editor-build` to build.
- Dev: `acacia-paths`, for the shared editor driver the integration tests
  include, which finds the editor UI under the engine source root.
- Dependents: `acacia-editor-app`, `acacia-editor-cli`,
  `acacia-play-child`, each calling `register` from
  its package editor list.

## Features

- `host`: the in-process editor (authoring, previews, project edits,
  session commands), `routes`, and the `host` route handler (serving
  `SkeletonBones` without `graph`); turned on by `acacia-editor-app`
  and `acacia-editor-cli`.
- `graph`: animator and pose previews, IK, pose masks, graph inspection/preview
  routes, and `GRAPH_LIVE_ADAPTERS`, over `acacia-graph-editor/animation3d`
  and `graph-authoring`.
- `animation2d`: the sprite clip preview, 2D skeletal clip dopesheet and
  Play inspection rows (`acacia.animation2d.skeletal`), and the shell's
  Animation panel.
- `shell`: the editor shell panels, the `RagdollMapping3D` component
  inspector (compiled by `build.rs`), and with `graph` the
  `AnimationGraph3D` schema and `AnimationInspector` window (reusing
  `inspector_lines` from `acacia-graph-editor`); turned on by
  `acacia-editor-app`.
- `world-view`: the World View stage and hydration; `rendering3d` adds
  `AnimationPlugin3D` there instead of `AnimationRuntimePlugin`.
- `runtime`: the imported-asset hydrator, over `acacia-loader`'s
  `ArtifactReader`, linked by `acacia-play-child`.

## Testing

- `src/tests/` mirrors `session`, `project`, `presentation`, `animation`,
  `animation_inspector`, `ragdoll_inspector`, and the authoring documents;
  `tests/integration/` (needs `runtime`) holds `host`, `shell` and
  `world_view` suites, and checks that the image links the animator
  inspection provider.
- Steps: `breadth.acacia-animation3d-editor` (features `runtime`, `host`,
  `graph`, `animation2d`, `shell`, `world-view`, `rendering3d`; the
  `import-worker-managed-editor` fixture and a .NET toolchain).

## Entry points

- `register`, called by the package editor lists of `acacia-editor-app`,
  `acacia-editor-cli` and `acacia-play-child`.
- The session traits re-exported from `session`, used by the shell.
- `open_animation_inspector`, the Window menu item of the Animation Inspector.
