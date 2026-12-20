# acacia-ui

The UI package's facade: `UIPlugin` assembles the UI crates into one
frame (input, scripts, style, layout, paint and upload) and the crate
re-exports the surface games and engine crates use.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Installs the UI resources, asset loaders, node component descriptors
  and every UI system in its phase and set.
- Re-exports the public UI surface of `acacia-ui-api`, `acacia-ui-core`,
  `acacia-ui-mount`, `acacia-ui-style`, `acacia-ui-input` and
  `acacia-ui-script` under one name.
- Decodes and validates `UICanvas` and `TextRenderer` node components,
  and encodes them under `authoring`.
- Provides the `"acacia.ui"` inspection provider for live Play
  inspection.
- Lists the stylesheets, images and fonts a scene's UI
  documents refer to, for the node asset barrier, resolving relative URLs
  as the mount does.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | the re-exported UI surface |
| `src/plugin.rs` | `UIPlugin`, `UIPluginWithOverlayTarget`, resources, loaders, schedule |
| `src/node_descriptors.rs` | `register_ui_canvas_descriptor`, `register_text_renderer_descriptor` |
| `src/inspection.rs` | `UIInspectionProvider`, `ui_inspection_provider` |
| `src/scene_assets.rs` | asset references a scene's UI components carry |
| `examples/platform_conformance.rs`, `examples/platform_conformance/` | platform scenarios at two scales |

## Key types

- `UIPlugin`: the UI frame with the default overlay target.
- `UIPluginWithOverlayTarget`: the same frame drawing its overlay into
  a named render target (`UIPlugin::with_overlay_target`).
- `UIInspectionProvider`: answers `UIInspectionQuery` for mounted
  canvases.

## Flow

1. `EarlyUpdate`: window input feed, then `ui_input_system` and
   `ui_accessibility_action_system`, then the script action publish,
   so actions reach every reader before `Update`. Each input step drains
   its listeners and pending defaults before routing the next step.
2. `LateUpdate`, before style: mount, extensions, script commands,
   popup state, synchronous listener dispatch and CSS loads. Tweens
   advance between this set and style.
3. `LateUpdate`: style, layout, shaping, popup placement, context
   claims and cursor sync, then semantics, the accessibility publish,
   the script snapshot and motion requests.
4. `PreRender`: surface layout, element images and `ui_paint_system`.
5. Per render output: `ui_gpu_upload_system` through
   `RenderOutputPreparers`, against that output's physical grid.

## Invariants and decisions

1. Building `UIPlugin` twice installs nothing twice: a second build
   finds `UIFrameContext` and returns. `UIPluginWithOverlayTarget` is
   an explicit re-target and always builds.
2. The presentation commands, snapshot and action cursor exist whether
   or not a script host is assembled, so a direct Rust caller and a
   script reach one surface.
3. The plugin installs `UITextEditQueue` and runs every UI input, prompt
   and cursor system whether or not `InputPlugin` is present, so a headless
   or render-only world runs every UI system.
4. Script commands written in `Update` apply in the same frame, before
   style resolves; the snapshot publishes after layout settles.
5. Dynamic image sources and frame pumps are CPU-side registries: a
   world without a device still attaches, paints and retires sources.
6. Scene asset collection is dependency metadata only; loading and
   activation belong to the node barrier.
7. A `UICanvas` refuses to decode unless its target camera is an
   enabled camera, its world placement is a 2D or 3D node
   (`acacia_node::node_dimension`) and its target window exists.

## Dependencies

- `acacia-ui-mount`, `acacia-ui-input`, `acacia-ui-script`,
  `acacia-ui-draw`, `acacia-ui-paint`, `acacia-ui-text`,
  `acacia-ui-style`, `acacia-ui-core`, `acacia-ui-api`,
  `acacia-input` (`default-features = false`), `acacia-input-core`;
  `acacia-app`, `acacia-ecs`, `acacia-events`, `acacia-node`,
  `acacia-loader`, `acacia-render`, `acacia-window`, `acacia-inspection`,
  `acacia-binary`, `acacia-api-desc`, `acacia-core`; `cssparser`,
  `uuid`.
- Must not depend on `acacia-editor`, `acacia-editor-host` or
  `acacia-editor-app` (`runtime_facing_crates_exclude_the_editor` in
  `dependency_contract`).
- Dependents: `acacia-runtime` and `acacia` (optional),
  `acacia-ui-ffi`, `acacia-ui-editor`, `acacia-build`,
  `acacia-tween`, `acacia-editor-host`,
  `acacia-editor-app`, `acacia-editor-manifest` and several editor
  crates.

## Features

- `dimension-2d`, `dimension-3d`: turn on the same features in
  `acacia-ecs`, `acacia-node` and `acacia-ui-paint` so world-space
  canvases resolve 2D or 3D placement transforms. Turned on by the
  dimension features of `acacia-runtime` and by the 2D and 3D physics,
  navigation and rendering features of `acacia`.
- `authoring`: encodes `UICanvas` and `TextRenderer` components and
  turns on `authoring` in `acacia-ui-mount` and `acacia-ui-paint`.
  Turned on by `acacia-build`, `acacia-runtime`'s `editor-host` and
  `acacia-editor-manifest`'s `editor-package-acacia-ui`.
- `test-support`: turns on `test-support` in `acacia-ui-style` and
  `acacia-ui-mount`; turned on by `acacia-tween`'s
  `test-fixtures` and editor dev-dependencies.

## Testing

- The authoring gallery mounts capture and capture-stop attributes and
  checks that their event masks reach the document.
- `src/tests/plugin/`: commands, render-only worlds.
- `src/tests/text_renderer_descriptor/`: the `UICanvas` and
  `TextRenderer` codecs, the canvas field checks and scene readiness.
- `src/tests/scene_assets.rs`: the asset keys a document's attributes
  and declarations and a stylesheet's font faces name;
  `src/tests/inspection.rs`: canvas snapshots.
- `src/tests/lib/`: canvas descriptors, scaling, reload, and
  `src/tests/lib/frame/` for whole frames of controls, text input,
  scrolling, selects and collections. The script frame tests cover
  synchronous listener writes, queued focus dispatch and canvas removal.
- `tests/integration/scripting_ffi/`: the scripting FFI's UI exports
  over compiled documents.
- `examples/platform_conformance.rs` runs its scenarios in `main`; no
  step runs it, and
  `crates/acacia-dev-catalog/src/step_catalog/deferred_targets.tsv`
  records why.
- Steps: `breadth.acacia-ui`, `gpu.ui-scripting-ffi-images` for
  `scripting_ffi::render_texture::`, `isolation.runtime-script-ui-lint`
  and `tween.native-ui`.

## Entry points

- `UIPlugin::with_overlay_target`, added by
  `crates/acacia-runtime/src/plugins/tail.rs`; `UIPlugin`, added by
  `crates/acacia-editor-manifest/src/lib.rs` and editor World View
  stages.
- `UIInspectionProvider`, registered by `UIPlugin`.
