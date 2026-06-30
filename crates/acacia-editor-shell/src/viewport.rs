//! Live engine render driver for the editor viewport.
//!
//! Builds a windowless `acacia` `App` with the shell's world-view plugin set,
//! loads the editor's current node file into it, and
//! renders it from an interactive editor camera to an offscreen `FrameTarget`.
//! Each frame is read back to CPU bytes with a pending GPU map and handed to
//! Slint as an ordinary image once ready.
//!
//! No shared wgpu device is involved: the engine keeps its own wgpu version and
//! the bytes are uploaded into Slint as an ordinary image (Slint 1.16 has no GPU
//! texture-import path, so CPU readback is the only option). The seam between the
//! engine and the UI is therefore a per-frame GPU->CPU->GPU round trip.
//!
//! Geometry is loaded only from real node data and the project's import cache.
//! Missing meshes stay missing; the viewport reports that state instead of
//! drawing stand-ins that could be mistaken for authored content.

use std::collections::HashMap;
use std::path::PathBuf;

#[path = "viewport/assets.rs"]
mod assets;
#[path = "viewport/camera.rs"]
mod camera;
#[path = "viewport/display.rs"]
mod display;
#[path = "viewport/drawing.rs"]
mod drawing;
#[path = "viewport/gizmo.rs"]
mod gizmo;
#[path = "viewport/grid.rs"]
mod grid;
#[path = "viewport/guides.rs"]
mod guides;
#[path = "viewport/interaction.rs"]
mod interaction;
#[path = "viewport/navigation.rs"]
mod navigation;
#[cfg(feature = "editor-package-acacia-render2d")]
#[path = "viewport/picking2d.rs"]
mod picking2d;
#[path = "viewport/picking3d.rs"]
mod picking3d;
#[path = "viewport/presentation.rs"]
mod presentation;
#[path = "viewport/profiler.rs"]
mod profiler;
#[path = "viewport/readback.rs"]
mod readback;
#[path = "viewport/rendering.rs"]
mod rendering;
#[path = "viewport/screen_camera_preview.rs"]
mod screen_camera_preview;
#[path = "viewport/selection.rs"]
mod selection;
#[path = "viewport/selection_overlay.rs"]
mod selection_overlay;
#[path = "viewport/sizing.rs"]
mod sizing;
#[path = "viewport/surfaces.rs"]
mod surfaces;
#[path = "viewport/transforms.rs"]
mod transforms;
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
#[path = "viewport/ui_debug.rs"]
mod ui_debug;
#[path = "viewport/world_loading.rs"]
mod world_loading;

use crate::viewport_world::build_editor_viewport_app;
use acacia_app::ProfilerPlugin;
use acacia_core::{AssetId, Entity};
#[cfg(test)]
use acacia_ecs::LocalTransform2D;
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D};
#[cfg(test)]
use acacia_editor_runtime::RuntimeUiCanvasSnapshot;
#[cfg(test)]
use acacia_gizmos::GizmoAxis;
use acacia_gizmos::GizmoTool;
use acacia_gpu::GpuDevice;
use acacia_loader::Handle;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{cube_mesh, Mesh};
#[cfg(test)]
use acacia_node::{Transform2DData, Transform3DData};
use acacia_render::camera::{Camera3D, CameraClearMode};
use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
use acacia_render::frame_target::FrameTarget;
#[cfg(test)]
use acacia_window::{WindowState, Windows};
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use assets::read_html_source_from_registry;
pub use camera::{EditorCamera, ViewportViewMode};
use camera::{RenderSurface, EDITOR_CAMERA_CLEAR_COLOR};
use display::{create_frame_target, sanitize_scale_factor, sync_display_resources};
#[cfg(all(test, feature = "editor-package-acacia-render2d"))]
use drawing::draw_editor_2d_grid;
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use drawing::draw_screen_rect;
#[cfg(test)]
use drawing::restore_rgba_rect;
use gizmo::GizmoDrag;
pub use gizmo::TransformValues;
#[cfg(test)]
use gizmo::{EDITOR_GIZMO_2D_X, EDITOR_GIZMO_2D_Y};
#[cfg(test)]
use glam::Mat4;
use glam::{Quat, Vec2, Vec3};
use grid::{
    build_grid_mesh, EDITOR_GRID_HALF_EXTENT, EDITOR_GRID_LINE_COUNT, EDITOR_GRID_LINE_THICKNESS,
};
#[cfg(test)]
use grid::{
    EDITOR_GRID_AXIS_THICKNESS_MULTIPLIER, EDITOR_GRID_MINOR_COLOR, EDITOR_GRID_X_AXIS_COLOR,
    EDITOR_GRID_Z_AXIS_COLOR,
};
#[cfg(test)]
use picking3d::ray_aabb;
#[cfg(test)]
use picking3d::{camera_ray_through_pixel, ray_aabb_world};
#[cfg(test)]
use readback::contain_rgba_nearest;
use readback::PendingViewportReadback;
#[cfg(test)]
use readback::{is_debug_magenta_contaminated, is_debug_magenta_frame, is_transparent_frame};

const EDITOR_GUIDE_CAMERA: [u8; 4] = [86, 166, 255, 190];
const EDITOR_GUIDE_CAMERA_SELECTED: [u8; 4] = [122, 210, 255, 255];
#[cfg(feature = "editor-package-acacia-ui")]
const EDITOR_GUIDE_CANVAS: [u8; 4] = [54, 230, 190, 185];
#[cfg(feature = "editor-package-acacia-ui")]
const EDITOR_GUIDE_CANVAS_SELECTED: [u8; 4] = [110, 255, 218, 255];
#[cfg(feature = "editor-package-acacia-ui")]
const EDITOR_GUIDE_SCREEN_CANVAS: [u8; 4] = [54, 230, 190, 130];
/// Drives one offscreen engine frame per `render()` call and returns the
/// rendered pixels as tightly packed RGBA8 (`width * height * 4`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct ScreenCameraPreviewTarget {
    size: [u32; 2],
    scale_factor: f32,
}

impl ScreenCameraPreviewTarget {
    fn new(width: u32, height: u32, scale_factor: f64) -> Self {
        Self {
            size: [width.max(1), height.max(1)],
            scale_factor: sanitize_scale_factor(scale_factor) as f32,
        }
    }
}

pub struct ViewportRenderer {
    app: acacia_app::App,
    camera: Entity,
    #[cfg(feature = "editor-package-acacia-render2d")]
    editor_camera_2d: Entity,
    editor_camera: EditorCamera,
    editor_camera_2d_position: Vec2,
    editor_camera_2d_world_height: Option<f32>,
    screen_camera_preview_target: Option<ScreenCameraPreviewTarget>,
    target: FrameTarget,
    width: u32,
    height: u32,
    gpu_ready: bool,
    /// Entities spawned by the most recent world load, despawned on the next
    /// `reload_world` so the viewport never accumulates stale geometry. The
    /// persistent editor camera (spawned in `new`) is never in this set.
    world_entities: Vec<Entity>,
    /// Maps each spawned world node back to its authoring node id, so a
    /// left-click pick (`pick_node_at`) resolves to the id `World.Selection.Set`
    /// expects. Rebuilt on every `set_world`/`reload_world`.
    entity_to_node: HashMap<Entity, String>,
    /// The project's per-profile mesh import cache directory
    /// (`<project>/.acacia-cache/imports/<profile>`), set by the shell once the
    /// project is known. When absent, mesh references remain unresolved.
    mesh_cache_dir: Option<PathBuf>,
    /// The project root directory, set by the shell alongside `mesh_cache_dir`.
    /// Used to resolve material source bytes from `assets.registry` when a
    /// referenced material is absent from the import cache. When absent,
    /// materials only resolve through the cache.
    project_root: Option<PathBuf>,
    /// The three persistent gizmo axis-handle entities (X, Y, Z), spawned once in
    /// `new` and kept out of `world_entities` so they survive `reload_world` like
    /// the editor camera. Hidden (MeshRenderer disabled) until a node is selected.
    gizmo_axes: [Entity; 3],
    /// Small endpoint caps for the gizmo axes so the handles read as arrows
    /// instead of only stretched boxes.
    gizmo_tips: [Entity; 3],
    /// Active manipulation tool; selects translate / rotate / scale on drag.
    gizmo_tool: GizmoTool,
    /// Whether the transform gizmo is shown + grabbable. False in the toolbar's
    /// Select tool, where a click only picks (no manipulation handles).
    gizmo_visible: bool,
    /// The selected node id (mirrored from the host each frame) whose world
    /// transform the gizmo follows; `None` hides the gizmo.
    selected_node: Option<String>,
    /// The in-progress gizmo drag, if any.
    gizmo_drag: Option<GizmoDrag>,
    /// The persistent ground-grid overlay entity (always visible), spawned in
    /// `new` and kept out of world_entities; excluded from picking.
    grid_entity: Entity,
    /// Explicit authoring camera mode. 3D keeps Z/perspective/orbit; 2D uses the
    /// flat XY editor camera when the world has 2D-renderable content.
    view_mode: ViewportViewMode,
    /// False until the user chooses a view mode. While false, a 2D-only loaded
    /// world may select the flat view initially so it does not open blank.
    view_mode_locked: bool,
    /// Console command registry (builtins + node commands). Held as a sibling of
    /// `app` so `execute_command` can pass `&mut app.world` without aliasing a
    /// world resource. Commands target the edit-time preview world.
    command_registry: acacia_console::CommandRegistry,
    /// Set once a tick panics: the world is left mid-unwind, so further updates
    /// are skipped (the viewport freezes on a blank frame) rather than re-ticking
    /// a corrupted `App`.
    poisoned: bool,
    /// Last completed viewport frame. Returned immediately while the next GPU
    /// readback is still pending so the Slint event loop never blocks in
    /// `Device::poll(wait_indefinitely())`.
    last_frame: Vec<u8>,
    pending_readback: Option<PendingViewportReadback>,
    completed_readbacks: u64,
    scale_factor: f64,
    current_surface: RenderSurface,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ViewportDebugStats {
    pub cameras_2d: usize,
    pub global_transforms_2d: usize,
    pub sprite_renderers: usize,
    pub sprite_catalog_hits: usize,
    pub sprite_loaded: usize,
    pub collected_sprites: usize,
    pub prepared_sprites: usize,
    pub prepared_atlases: usize,
    pub prepared_placeholder_atlases: usize,
    pub prepared_viewable_atlases: usize,
    pub prepared_alpha_max: u8,
    pub first_sprite_x: f32,
    pub first_sprite_y: f32,
    pub tilemaps: usize,
    pub tile_catalog_hits: usize,
    pub tile_loaded: usize,
    pub asset_preload_sprites: usize,
    pub asset_preload_anim_clips: usize,
    pub asset_preload_tilesets: usize,
    pub asset_preload_tile_data: usize,
    pub asset_loading: usize,
    pub asset_failed: usize,
    pub asset_missing: usize,
    pub prepared_tilemaps: usize,
    pub prepared_tile_cells: usize,
    pub prepared_nonzero_tiles: usize,
    pub prepared_tile_atlases: usize,
    pub prepared_tile_viewable_atlases: usize,
    pub sprite_render_resources: bool,
    pub sprite_view_buffer: bool,
    pub sprite_prepared_frame: bool,
    pub sprite_instance_buffer: bool,
    pub tilemap_render_resources: bool,
    pub fullscreen_pipeline: bool,
    pub readback_pending: bool,
    pub completed_readbacks: u64,
}

impl ViewportRenderer {
    /// Build the headless render app at the given size with an editor camera but
    /// no world yet (call [`set_world`](Self::set_world) to load one).
    ///
    /// Returns a renderer even if no GPU adapter is available; in that case
    /// `render()` yields an opaque-black buffer and `gpu_ready()` is false.
    pub fn new(width: u32, height: u32) -> Self {
        let width = width.max(1);
        let height = height.max(1);

        let mut app = build_editor_viewport_app();
        // Per-frame ECS timing (phases + systems) into a ring buffer. The editor
        // profiler panel reads `ProfilerStateRes` back each tick, the same way
        // `render()` reads `GpuDevice`/`TextureStore` after `app.update()`.
        app.add_plugin(ProfilerPlugin);
        // Camera3D is registered by RenderGraphPlugin and GlobalTransform3D by the
        // preview app; both registrations are idempotent.
        app.world.register_component::<Camera3D>("Camera3D");
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");
        #[cfg(feature = "editor-package-acacia-ui")]
        app.world
            .insert_resource(acacia_ui_paint::UiScreenCameraAuthoringPreview::default());
        sync_display_resources(&mut app.world, width, height, 1.0);

        let editor_camera = EditorCamera::default();
        let camera = app.world.spawn();
        app.world.add_component(
            camera,
            Camera3D {
                clear_mode: CameraClearMode::SolidColor,
                clear_color: EDITOR_CAMERA_CLEAR_COLOR,
                // Outrank any camera authored in the world so the editor view wins.
                priority: 1000,
                ..Camera3D::default()
            },
        );
        app.world
            .add_component(camera, editor_camera.global_transform());

        #[cfg(feature = "editor-package-acacia-render2d")]
        let editor_camera_2d = app.world.spawn();
        #[cfg(feature = "editor-package-acacia-render2d")]
        {
            app.world.add_component(
                editor_camera_2d,
                acacia_render2d::Camera2D {
                    enabled: false,
                    priority: 10_000,
                    background_color: EDITOR_CAMERA_CLEAR_COLOR,
                    ..Default::default()
                },
            );
            app.world
                .add_component(editor_camera_2d, GlobalTransform2D::identity());
        }

        // Persistent transform-gizmo handles: one coloured box per axis, hidden
        // (MeshRenderer disabled) until a node is selected. Spawned outside
        // world_entities so they survive reload_world, like the editor camera.
        let gizmo_mesh = Handle::<Mesh>::new(AssetId::new());
        gizmo_mesh.set_loading();
        gizmo_mesh.set_loaded(cube_mesh());
        let axis_colors = [
            [0.90, 0.22, 0.20, 1.0], // X
            [0.30, 0.85, 0.28, 1.0], // Y
            [0.28, 0.48, 0.95, 1.0], // Z
        ];
        let gizmo_axes: [Entity; 3] = std::array::from_fn(|i| {
            let entity = app.world.spawn();
            let material = MaterialId(AssetId::new());
            if let Some(store) = app.world.get_resource_mut::<MaterialStore>() {
                store.insert(
                    material,
                    UnlitMaterial {
                        base_color: axis_colors[i],
                        ..Default::default()
                    },
                );
            }
            app.world.add_component(
                entity,
                MeshFilter {
                    mesh: gizmo_mesh.clone(),
                    lod_meshes: Vec::new(),
                },
            );
            app.world.add_component(
                entity,
                MeshRenderer {
                    material,
                    enabled: false,
                    ..Default::default()
                },
            );
            app.world.add_component(
                entity,
                GlobalTransform3D {
                    position: Vec3::ZERO,
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            entity
        });
        let gizmo_tips: [Entity; 3] = std::array::from_fn(|i| {
            let entity = app.world.spawn();
            let material = MaterialId(AssetId::new());
            if let Some(store) = app.world.get_resource_mut::<MaterialStore>() {
                store.insert(
                    material,
                    UnlitMaterial {
                        base_color: axis_colors[i],
                        ..Default::default()
                    },
                );
            }
            app.world.add_component(
                entity,
                MeshFilter {
                    mesh: gizmo_mesh.clone(),
                    lod_meshes: Vec::new(),
                },
            );
            app.world.add_component(
                entity,
                MeshRenderer {
                    material,
                    enabled: false,
                    ..Default::default()
                },
            );
            app.world.add_component(
                entity,
                GlobalTransform3D {
                    position: Vec3::ZERO,
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            entity
        });

        // A persistent ground grid on the XZ plane, always visible. Spawned like
        // the gizmo handles (outside world_entities) so it survives reload_world,
        // and excluded from picking.
        let grid_mesh = Handle::<Mesh>::new(AssetId::new());
        grid_mesh.set_loading();
        grid_mesh.set_loaded(build_grid_mesh(
            EDITOR_GRID_HALF_EXTENT,
            EDITOR_GRID_LINE_COUNT,
            EDITOR_GRID_LINE_THICKNESS,
        ));
        let grid_material = MaterialId(AssetId::new());
        if let Some(store) = app.world.get_resource_mut::<MaterialStore>() {
            store.insert(
                grid_material,
                UnlitMaterial {
                    base_color: [1.0, 1.0, 1.0, 1.0],
                    ..Default::default()
                },
            );
        }
        let grid_entity = app.world.spawn();
        app.world.add_component(
            grid_entity,
            MeshFilter {
                mesh: grid_mesh,
                lod_meshes: Vec::new(),
            },
        );
        app.world.add_component(
            grid_entity,
            MeshRenderer {
                material: grid_material,
                ..Default::default()
            },
        );
        app.world.add_component(
            grid_entity,
            GlobalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let gpu_ready = app.world.get_resource::<GpuDevice>().is_some();

        let target = create_frame_target(&mut app.world, width, height);

        // Console command registry: builtins (help/find/spawn-empty/...) plus the
        // node commands (node.load). Commands run against this preview world.
        let mut command_registry = acacia_console::CommandRegistry::new();
        acacia_console::register_builtin_commands(&mut command_registry);
        acacia_node::register_node_console_commands(&mut command_registry);

        Self {
            app,
            camera,
            #[cfg(feature = "editor-package-acacia-render2d")]
            editor_camera_2d,
            editor_camera,
            editor_camera_2d_position: Vec2::ZERO,
            editor_camera_2d_world_height: None,
            screen_camera_preview_target: None,
            target,
            width,
            height,
            gpu_ready,
            world_entities: Vec::new(),
            entity_to_node: HashMap::new(),
            mesh_cache_dir: None,
            project_root: None,
            gizmo_axes,
            gizmo_tips,
            gizmo_tool: GizmoTool::Move,
            gizmo_visible: true,
            selected_node: None,
            gizmo_drag: None,
            grid_entity,
            view_mode: ViewportViewMode::D3,
            view_mode_locked: false,
            command_registry,
            poisoned: false,
            last_frame: opaque_black(width, height),
            pending_readback: None,
            completed_readbacks: 0,
            scale_factor: 1.0,
            current_surface: RenderSurface::Editor,
        }
    }
}

/// Opaque-black RGBA8 buffer of the given size.
fn opaque_black(width: u32, height: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (width * height * 4) as usize];
    for px in buf.chunks_exact_mut(4) {
        px[3] = 255;
    }
    buf
}

#[cfg(test)]
#[path = "viewport/tests.rs"]
mod tests;
