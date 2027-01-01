# acacia-rendering3d-editor

The editor side of the `acacia-rendering3d` package: the World View's 3D
world, the background lighting bakes, and the 3D pieces the editor
runtime and host ask packages for, registered rather than named by them.

Package: `acacia-rendering3d`. Zone: tooling.

## Responsibilities

- Extends the World View (`acacia-rendering-editor` registers
  `WORLD_VIEW_FACTORY`): the 3D plugins and render features of its app
  (the selection outline among them), the editor camera, the ground grid,
  mesh picking, the mesh triangles the selection outline rings, runtime
  camera status, camera effect following, import hydration and 3D guides.
- Runs the lighting bakes in the background: scene lighting traced by
  `acacia-lightbake` on a worker thread, reflection probes captured by
  the Viewport's renderer, and their publication as the saved world's
  baked sources.
- Reads imported meshes and materials into worlds drawn outside the
  World View, with placeholders for what the import store cannot serve.
- Describes the 3D main camera for the Game View status line, binds
  camera and material tween previews, composes 3D world transforms and
  the local transform that keeps one under a new parent, frames model thumbnails, reads model meshes and creates primitive mesh
  assets, each in one undo step.
- Draws nothing itself: rendering is `acacia-render3d`, `acacia-material`
  and `acacia-post`, and the editor crates own the contracts it fills.

## Layout

| Module | Responsibility |
|---|---|
| `world_view` | `stages` (plugins and pipeline features), `view` (`Editor3dView`), `camera`, `camera_effects`, `runtime_camera`, `grid`, `picking`, `guides`, `preview_markers`, `stats`, `history` (what an edited world starts over and the components it edits in place; trails, instances and capturing probes need a load) |
| `lighting_bakes` | `LightingBakes` with its `worker`, `input` (`LightingBakeInputError`) and `schema` (the `LightingBakeProfileAsset` data schema) |
| `lighting` | Reflection bake requests, the inspector's lighting status, the lighting guide view |
| `imported_assets` | The `ImportedAssetHydrator` and its placeholder stand-in |
| `camera_status`, `projection` | The `Camera3D` describer of the Game View status line |
| `editor_capture` | The editor viewport a project test captures |
| `tween_preview` | Camera field of view and renderer material tween bindings: a material parameter binds the renderer entity's override of the property its name keys, so a preview writes that entity's set in the viewport world alone and its restore puts the set back |
| `world_transform3d`, `model_meshes`, `model_thumbnails`, `primitive_meshes` | World transform composition and localizing, model mesh reading, the thumbnail world, the primitive mesh asset template |

## Key types

- `Editor3dView`: the `WorldView3d` the World View draws through: an
  editor `Camera3D` at priority 1000, the grid overlay, and the
  hydration, picking and guide hooks.
- `LightingBakes`: the one active bake and its `Work` (capture, trace or
  publish), plus the threads that cancelled bakes leave behind.
- `EditorOverlays3D`: the editor overlay entities (the ground grid).
- `ThumbnailCameraFraming`: a finite camera pose and depth range that
  frames model bounds (`frame_thumbnail_camera`).

## Flow

1. `start` snapshots the saved world as `Input`, refusing Play mode,
   unsaved changes and a second bake.
2. A reflection bake asks the Viewport's renderer for a
   `ReflectionBakeTicket` per active probe (`request_reflection_bakes`);
   a scene bake runs `bake_scene_lighting` on a worker with a
   `BakeControl` for progress and cancellation.
3. `tick` collects the results, and a publish thread writes the
   `SceneBake` or each probe's `baked_path` source.

## Invariants and decisions

1. Every contribution is a constant registered with the `EditorRegistry`
   under the `acacia-rendering3d` package by `register`, so the editor
   runtime and host carry no 3D rendering of their own.
2. Its World View stages add the 3D plugins (order 0), remove the
   required tone map, composite and immediate overlay features (30),
   then add `AcaciaTonemapFeature` (40) and `AcaciaCompositeFeature`
   with `AcaciaSelectionOutlineFeature` and
   `AcaciaImmediateOverlayFeature` (80).
3. The editor camera draws alone through `ExclusiveCamera3D`, leaving the
   authored cameras' enable state to the Game View. It follows the lens
   optics and effects of the camera the runtime main-camera rule would
   pick, keeping its own field of view and clip planes, and
   `CameraEffectAvailability` turns lens effects off when none is
   followed.
4. World View and offscreen worlds hydrate through `acacia-world-hydrate`,
   handing undecodable outputs back to their reader. Offscreen, an
   unresolved mesh gets a placeholder cube (dropping `SkinnedMeshRenderer`);
   a missing builtin material gets an unlit placeholder, leaving authored
   `MaterialInstance` assets for `AuthoredMaterialStore`.
5. One lighting bake runs at a time. A bake whose saved world stops
   matching its `Input` is retired before publication, worker panics
   become failures, an undecodable input fails the job and is reported
   for import from source, and publication refuses a world source or
   import store generation that changed.
6. Picking tests rays against the world bounds of loaded meshes, skipping
   `ShadowsOnly` renderers and the grid overlay.
7. Thumbnail framing stays finite: inverted, zero-size or non-finite
   bounds collapse to a unit box.
8. The crate forbids `unsafe`.
9. The 3D guides draw in the `ViewportPalette` the viewport passes to
   `WorldView3d::draw_guides`: cameras, lights and probes take its guide
   color, the accent for every selected entity; the lightmap texel density
   shows on the active entity, the last selected. Probe validity and
   texel density take the status colors by meaning. Cameras and lights draw
   only while the painter shows their `GizmoKind`; `guides::lights`
   draws each light's reach and hands out the point and spot light
   handles, and `register` marks lights and `Camera3D` with icons.
10. The ground grid is an opaque unlit mesh, so its line colors are the
    theme's tokens at the grid's opacities composited over the canvas
    color. Each bar is built in `EDITOR_GRID_BAR_PIECES` pieces so its
    vertex colors fade into the canvas color over the outer
    `GRID_3D_FADE_OUTER_FRACTION` of the half extent.

## Dependencies

- `acacia-render3d`, `acacia-material`, `acacia-mesh`,
  `acacia-world-hydrate`, `acacia-loader`, `acacia-editor-protocol`,
  `acacia-ecs`, `acacia-core`; behind features `acacia-editor-runtime`,
  `acacia-editor`, `acacia-editor-host`, `acacia-editor-theme`,
  `acacia-lightbake` (`scene`), `acacia-light3d`, `acacia-import`,
  `acacia-node`, `acacia-rendering-editor`, `acacia-post` (`post3d`),
  `acacia-render`, `acacia-line`, `acacia-tween` and
  `acacia-tweening-editor`.
- Dependents: `acacia-editor-app`, `acacia-editor-cli`,
  `acacia-play-child`; `acacia-environment-editor` in its tests.

## Features

- `runtime`: camera status and imported asset hydration for the editor runtime.
- `host`: lighting bakes and their profile schema, world transforms,
  thumbnails, model meshes and primitive meshes.
- `world-view`: the World View, with `host`; turns on
  `acacia-material/profiler-gpu`.
- `tweening`: the tween preview bindings.
- `project-tests`: `editor_capture`, with `world-view`.
- `benchmarks`: `benches/{play_tick,world_view_move}.rs` and `examples/startup_latency.rs`.

## Testing

- `src/tests/`: geometry, primitive meshes, thumbnail framing, model meshes,
  transforms, picking, ground grid, lights, view history, and worker bakes.
- `tests/integration/` (`runtime`): camera status, `tween_preview`
  (`tweening`), `world_view_rendering_*` (`world-view`),
  `world_view_tweening_rendering3d`, and `runtime_editor_capture`
  (`project-tests`).
- Steps: `breadth.acacia-rendering3d-editor` (`.doc`, `.integration`),
  `gpu.host-model-thumbnails`, `gpu.rendering3d-viewport` (`import-worker`),
  `gpu.rendering3d-viewport-tweening` (`import-worker`),
  `gpu.project-tests-editor-capture`, `formal.reachability.benchmark-workloads`.

## Entry points

- `register`, called from the `package_editors` module of
  `acacia-editor-app`, `acacia-editor-cli` and `acacia-play-child`.
