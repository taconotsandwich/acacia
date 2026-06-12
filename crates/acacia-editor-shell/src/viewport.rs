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

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, TryRecvError};
use std::time::Duration;

use crate::viewport_world::{
    build_editor_viewport_app, canonicalize_node_file, hydrate_material_assets, hydrate_mesh_assets,
};
use acacia_app::{ProfilerConfigRes, ProfilerPlugin, ProfilerStateRes};
use acacia_core::{AssetId, Entity};
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D, LocalTransform2D, World};
use acacia_gizmos::{
    gizmo_hit_test, gizmo_screen_scale, project_mouse_onto_axis, project_mouse_onto_plane,
    GizmoAxis, GizmoTool,
};
use acacia_gpu::{GpuDevice, TextureFormat, TextureHandle, TextureStore};
use acacia_loader::{AssetServer, BinaryCatalog, Handle, HandleState, LocalProvider};
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{cube_mesh, BoundingBox, Mesh, VertexFormat};
use acacia_node::{load_node_file_into_world_with_sources, NodeComponentRegistry, NodeFile};
use acacia_profiler::{trace_export::export_chrome_trace, ProfilerSnapshot};
use acacia_render::camera::{Camera3D, CameraClearMode, Projection};
use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
use acacia_render::frame_target::{FrameTarget, FrameTargetDescriptor, FrameTargetKind};
use glam::{Mat4, Quat, Vec2, Vec3};

const EDITOR_2D_GRID_TARGET_PX: f32 = 48.0;
const EDITOR_2D_GRID_MAX_LINES: i32 = 4096;
const EDITOR_2D_GRID_MINOR: [u8; 4] = [210, 216, 226, 54];
const EDITOR_2D_GRID_MAJOR: [u8; 4] = [232, 236, 244, 86];
const EDITOR_2D_GRID_AXIS_X: [u8; 4] = [232, 96, 96, 150];
const EDITOR_2D_GRID_AXIS_Y: [u8; 4] = [96, 220, 132, 150];

/// Editor world-view camera: an orbit rig with WASD freelook, driven by the
/// Unity navigation bindings. The eye position is *derived* from
/// `(pivot, yaw, pitch, distance)` every frame so it never accumulates drift,
/// and the view always looks at `pivot`.
pub struct EditorCamera {
    /// World-space point the camera orbits around / looks at.
    pivot: Vec3,
    /// Yaw around world +Y, radians.
    yaw: f32,
    /// Pitch around the camera's local +X, radians, clamped near +/-90 deg.
    pitch: f32,
    /// Orbit radius (eye-to-pivot distance).
    distance: f32,
    /// Freelook movement speed, world units per second.
    fly_speed: f32,
}

/// Just under 90 degrees, so the orbit never gimbal-flips over the pole.
const PITCH_LIMIT: f32 = 1.553_343;
const MIN_DISTANCE: f32 = 0.05;
const ORBIT_SENSITIVITY: f32 = 0.005;
const ZOOM_SENSITIVITY: f32 = 0.0015;
const PAN_SENSITIVITY: f32 = 0.0015;
const EDITOR_CAMERA_CLEAR_COLOR: [f32; 4] = [0.10, 0.11, 0.13, 1.0];
const EDITOR_CAMERA_2D_FALLBACK_ZOOM: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WorldCameraMode {
    Editor,
    Runtime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RenderSurface {
    Editor,
    Runtime,
}

impl Default for EditorCamera {
    fn default() -> Self {
        // A gentle three-quarter view looking down at the origin.
        Self {
            pivot: Vec3::ZERO,
            yaw: 0.6,
            pitch: -0.5,
            distance: 8.0,
            fly_speed: 6.0,
        }
    }
}

impl EditorCamera {
    /// Orientation: yaw about world Y, then pitch about local X.
    fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.pitch)
    }

    /// World-space eye position. The view looks down -Z, so +Z points back toward
    /// the eye; pushing the pivot along +Z by `distance` lands on the eye.
    pub fn eye(&self) -> Vec3 {
        self.pivot + self.rotation() * (Vec3::Z * self.distance)
    }

    /// The point the camera looks at (orbit pivot). The gizmo math reconstructs
    /// the same view from `(eye, target)`, so this must stay the look-at target.
    pub fn target(&self) -> Vec3 {
        self.pivot
    }

    /// The camera entity's world transform. `Camera3D::view_matrix` reads forward
    /// as `rotation * -Z` and up as `rotation * Y`; with this transform that
    /// forward points exactly at `pivot`.
    pub fn global_transform(&self) -> GlobalTransform3D {
        GlobalTransform3D {
            position: self.eye(),
            rotation: self.rotation(),
            scale: Vec3::ONE,
        }
    }

    /// Alt+LMB orbit: yaw/pitch by a mouse delta in pixels.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * ORBIT_SENSITIVITY;
        self.pitch = (self.pitch - dy * ORBIT_SENSITIVITY).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// MMB pan: slide the pivot in the camera's screen plane. Scaled by distance
    /// so it feels the same at any zoom level.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let rot = self.rotation();
        let right = rot * Vec3::X;
        let up = rot * Vec3::Y;
        let scale = self.distance * PAN_SENSITIVITY;
        self.pivot += (-dx * right + dy * up) * scale;
    }

    /// Wheel zoom: exponential dolly toward/away from the pivot. Positive `delta`
    /// zooms in.
    pub fn zoom(&mut self, delta: f32) {
        let factor = (-delta * ZOOM_SENSITIVITY).exp();
        self.distance = (self.distance * factor).max(MIN_DISTANCE);
    }

    /// RMB-drag look: first-person turn. The eye stays put and the pivot moves,
    /// so a subsequent WASD fly travels along the new look direction.
    pub fn look(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        self.yaw -= dx * ORBIT_SENSITIVITY;
        self.pitch = (self.pitch - dy * ORBIT_SENSITIVITY).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        self.pivot = eye - self.rotation() * (Vec3::Z * self.distance);
    }

    /// WASD/QE freelook: translate eye and pivot together. `dir` is in camera
    /// space (x=right, y=up, z=back toward the eye); `dt` is seconds.
    pub fn fly(&mut self, dir: Vec3, dt: f32) {
        if dir == Vec3::ZERO {
            return;
        }
        let world = self.rotation() * dir.normalize();
        self.pivot += world * self.fly_speed * dt;
    }

    /// Frame a world-space sphere (center + radius), e.g. the scene bounds.
    pub fn frame(&mut self, center: Vec3, radius: f32) {
        self.pivot = center;
        self.distance = (radius * 2.5).max(MIN_DISTANCE);
    }
}

/// How many recent frames the profiler panel's timeline graph displays. The
/// underlying ring buffer keeps far more (`ProfilerConfig::ring_buffer_capacity`);
/// this only bounds how many bars the snapshot ships to the UI each tick.
const MAX_PROFILER_SUMMARIES: usize = 240;

/// Thin axis-box half-thickness as a fraction of the on-screen gizmo length.
const GIZMO_THICKNESS: f32 = 0.06;

/// A node's local transform — the triple `EditorService::set_node_transform`
/// consumes. A gizmo drag produces a fresh one of these each mouse move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformValues {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

/// An in-progress gizmo drag. Everything needed to turn an absolute mouse
/// position into a new transform is captured on mouse-down, so each move
/// computes an absolute delta from the start and never accumulates drift.
struct GizmoDrag {
    tool: GizmoTool,
    axis: GizmoAxis,
    axis_dir: Vec3,
    /// World-space gizmo origin (the selected node's world position) at start.
    origin: Vec3,
    /// Mouse projection onto the drag axis at start (translate/scale).
    start_axis_point: Vec3,
    /// In-plane mouse angle at start (rotate).
    start_angle: f32,
    /// The selected node's local transform at start.
    start: TransformValues,
    /// On-screen gizmo length at start (scale-tool sensitivity reference).
    gizmo_scale: f32,
}

/// Unit world-space direction for a gizmo axis (`None` collapses to zero).
fn axis_unit(axis: GizmoAxis) -> Vec3 {
    match axis {
        GizmoAxis::X => Vec3::X,
        GizmoAxis::Y => Vec3::Y,
        GizmoAxis::Z => Vec3::Z,
        GizmoAxis::None => Vec3::ZERO,
    }
}

fn projection_status(projection: &Projection) -> String {
    match projection {
        Projection::Perspective {
            fov_y,
            aspect,
            near,
            far,
        } => format!(
            "Perspective fov {:.1} aspect {:.2} near {:.2} far {:.0}",
            fov_y.to_degrees(),
            aspect,
            near,
            far
        ),
        Projection::Orthographic {
            left,
            right,
            bottom,
            top,
            near,
            far,
        } => format!(
            "Orthographic {:.2}x{:.2} near {:.2} far {:.0}",
            right - left,
            top - bottom,
            near,
            far
        ),
    }
}

/// Signed angle of `v` within the plane whose normal is `axis`, measured from an
/// arbitrary but stable in-plane reference. Used to turn a rotate-drag into a
/// delta angle about `axis`.
fn angle_in_plane(v: Vec3, axis: Vec3) -> f32 {
    // Build a stable basis (u, w) spanning the plane normal to `axis`.
    let reference = if axis.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let u = (reference - axis * reference.dot(axis)).normalize_or_zero();
    let w = axis.cross(u);
    v.dot(w).atan2(v.dot(u))
}

/// Drives one offscreen engine frame per `render()` call and returns the
/// rendered pixels as tightly packed RGBA8 (`width * height * 4`).
pub struct ViewportRenderer {
    app: acacia_app::App,
    camera: Entity,
    editor_camera_2d: Entity,
    editor_camera: EditorCamera,
    editor_camera_2d_position: Vec2,
    editor_camera_2d_world_height: Option<f32>,
    target: FrameTarget,
    width: u32,
    height: u32,
    gpu_ready: bool,
    /// Entities spawned by the most recent world load, despawned on the next
    /// `reload_world` so the viewport never accumulates stale geometry. The
    /// persistent editor camera (spawned in `new`) is never in this set.
    world_entities: Vec<Entity>,
    /// Maps each spawned world node back to its authoring node id, so a
    /// left-click pick (`pick_node_at`) resolves to the id `Scene.Selection.Set`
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

#[derive(Debug, Clone, Copy, Default)]
struct ViewportAssetStatus {
    sprites: usize,
    anim_clips: usize,
    tilesets: usize,
    tile_data: usize,
    loading: usize,
    failed: usize,
    missing: usize,
}

struct PendingViewportReadback {
    staging: wgpu::Buffer,
    receiver: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    height: u32,
    padded_bytes_per_row: u32,
    unpadded_bytes_per_row: u32,
}

/// Read the source bytes an `assets.registry` entry points at for `id`. Used to
/// resolve both material `.acaciadata` bytes and source texture images that are
/// absent from the import cache. `CopyImporter` copies `.acaciadata` verbatim,
/// so a material's source bytes match what its cache entry would hold. Returns
/// `None` when the registry, the entry, or the source file is missing or
/// unreadable.
fn read_source_from_registry(project_root: &Path, id: AssetId) -> Option<Vec<u8>> {
    let registry_text = std::fs::read_to_string(project_root.join("assets.registry")).ok()?;
    let registry = acacia_asset::AssetRegistry::from_toml(&registry_text).ok()?;
    let entry = registry.lookup(id)?;
    std::fs::read(project_root.join(&entry.path)).ok()
}

fn preload_viewport_asset_handles(world: &World) {
    let refs = collect_viewport_asset_refs(world);
    let Some(server) = world.get_resource::<AssetServer>() else {
        return;
    };
    for id in refs.sprites {
        server.load::<acacia_sprite::Sprite>(id);
    }
    for id in refs.anim_clips {
        server.load::<acacia_sprite::AnimationClip2D>(id);
    }
    for id in refs.tilesets {
        server.load::<acacia_tilemap::Tileset>(id);
    }
    for id in refs.tile_data {
        server.load::<acacia_tilemap::TileData>(id);
    }
}

fn viewport_asset_status(world: &World) -> ViewportAssetStatus {
    let refs = collect_viewport_asset_refs(world);
    let mut status = ViewportAssetStatus {
        sprites: refs.sprites.len(),
        anim_clips: refs.anim_clips.len(),
        tilesets: refs.tilesets.len(),
        tile_data: refs.tile_data.len(),
        ..Default::default()
    };
    let Some(server) = world.get_resource::<AssetServer>() else {
        return status;
    };

    count_asset_states::<acacia_sprite::Sprite>(server, &refs.sprites, &mut status);
    count_asset_states::<acacia_sprite::AnimationClip2D>(server, &refs.anim_clips, &mut status);
    count_asset_states::<acacia_tilemap::Tileset>(server, &refs.tilesets, &mut status);
    count_asset_states::<acacia_tilemap::TileData>(server, &refs.tile_data, &mut status);
    status
}

#[derive(Default)]
struct ViewportAssetRefs {
    sprites: HashSet<AssetId>,
    anim_clips: HashSet<AssetId>,
    tilesets: HashSet<AssetId>,
    tile_data: HashSet<AssetId>,
}

fn collect_viewport_asset_refs(world: &World) -> ViewportAssetRefs {
    let mut refs = ViewportAssetRefs::default();
    for (_, renderer) in world.iter_all_instances::<acacia_sprite::SpriteRenderer2D>() {
        push_asset_id(&mut refs.sprites, renderer.sprite.id());
    }
    for (_, animator) in world.iter_all_instances::<acacia_sprite::Animator2D>() {
        push_asset_id(&mut refs.anim_clips, animator.animation().id());
    }
    for (_, tilemap) in world.iter_all_instances::<acacia_tilemap::Tilemap>() {
        push_asset_id(&mut refs.tilesets, tilemap.tileset.id());
        push_asset_id(&mut refs.tile_data, tilemap.tile_data.id());
    }
    refs
}

fn push_asset_id(ids: &mut HashSet<AssetId>, id: AssetId) {
    if id != AssetId::NIL {
        ids.insert(id);
    }
}

fn count_asset_states<T: acacia_core::Asset>(
    server: &AssetServer,
    ids: &HashSet<AssetId>,
    status: &mut ViewportAssetStatus,
) {
    for id in ids {
        match server
            .get_handle::<T>(*id)
            .map(|handle| handle.state())
            .unwrap_or(HandleState::Missing)
        {
            HandleState::Loading => status.loading += 1,
            HandleState::Failed => status.failed += 1,
            HandleState::Missing | HandleState::NotLoaded => status.missing += 1,
            HandleState::Loaded => {}
        }
    }
}

impl ViewportRenderer {
    /// Build the headless render app at the given size with an editor camera but
    /// no scene yet (call [`set_world`](Self::set_world) to load one).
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
        app.world
            .insert_resource(acacia_sprite::ScreenSize { width, height });

        let editor_camera = EditorCamera::default();
        let camera = app.world.spawn();
        app.world.add_component(
            camera,
            Camera3D {
                clear_mode: CameraClearMode::SolidColor,
                clear_color: EDITOR_CAMERA_CLEAR_COLOR,
                // Outrank any camera authored in the scene so the editor view wins.
                priority: 1000,
                ..Camera3D::default()
            },
        );
        app.world
            .add_component(camera, editor_camera.global_transform());

        let editor_camera_2d = app.world.spawn();
        app.world.add_component(
            editor_camera_2d,
            acacia_sprite::Camera2D {
                enabled: false,
                priority: 10_000,
                background_color: EDITOR_CAMERA_CLEAR_COLOR,
                ..Default::default()
            },
        );
        app.world
            .add_component(editor_camera_2d, GlobalTransform2D::identity());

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

        // A persistent ground grid on the XZ plane, always visible. Spawned like
        // the gizmo handles (outside world_entities) so it survives reload_world,
        // and excluded from picking.
        let grid_mesh = Handle::<Mesh>::new(AssetId::new());
        grid_mesh.set_loading();
        grid_mesh.set_loaded(build_grid_mesh(10.0, 10, 0.012));
        let grid_material = MaterialId(AssetId::new());
        if let Some(store) = app.world.get_resource_mut::<MaterialStore>() {
            store.insert(
                grid_material,
                UnlitMaterial {
                    base_color: [0.32, 0.34, 0.38, 1.0],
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
            editor_camera_2d,
            editor_camera,
            editor_camera_2d_position: Vec2::ZERO,
            editor_camera_2d_world_height: None,
            target,
            width,
            height,
            gpu_ready,
            world_entities: Vec::new(),
            entity_to_node: HashMap::new(),
            mesh_cache_dir: None,
            project_root: None,
            gizmo_axes,
            gizmo_tool: GizmoTool::Move,
            gizmo_visible: true,
            selected_node: None,
            gizmo_drag: None,
            grid_entity,
            command_registry,
            poisoned: false,
            last_frame: opaque_black(width, height),
            pending_readback: None,
            completed_readbacks: 0,
        }
    }

    /// Point the viewport at the project's mesh import cache so `set_world` can
    /// load real geometry. `dir` is the per-profile import directory, e.g.
    /// `<project>/.acacia-cache/imports/desktop`. Takes effect on the next
    /// `set_world`/`reload_world`.
    pub fn set_mesh_cache_dir(&mut self, dir: PathBuf) {
        self.mesh_cache_dir = Some(dir);
    }

    /// Point the viewport at the project root so `set_world` can resolve
    /// material source bytes from `assets.registry` for materials that are not
    /// in the import cache. Takes effect on the next `set_world`/`reload_world`.
    pub fn set_project_root(&mut self, dir: PathBuf) {
        self.project_root = Some(dir);
    }

    /// Mount a built runtime data directory (`.../data` containing
    /// `catalog.bin`) so 2D sprites, atlases, tile data, and imported textures
    /// resolve through the same asset server path as the runtime.
    pub fn mount_asset_data_dir(&mut self, dir: PathBuf) -> Result<(), String> {
        let catalog_path = dir.join("catalog.bin");
        if !catalog_path.exists() {
            return Err(format!(
                "asset catalog not found at {}",
                catalog_path.display()
            ));
        }

        let bytes = std::fs::read(&catalog_path)
            .map_err(|err| format!("read {} failed: {err}", catalog_path.display()))?;
        let catalog = BinaryCatalog::from_bytes(&bytes)
            .map_err(|err| format!("decode {} failed: {err}", catalog_path.display()))?;
        let server = self
            .app
            .world
            .get_resource_mut::<AssetServer>()
            .ok_or("asset server is not registered")?;
        server.add_catalog(catalog);
        server.add_provider(LocalProvider::new(dir));
        Ok(())
    }

    /// Execute a console command string against the viewport's preview world and
    /// return its result. Commands operate on the edit-time preview world (which
    /// has scripts dropped), not a running play session.
    pub fn execute_command(&mut self, input: &str) -> acacia_console::CommandResult {
        self.command_registry
            .execute_with_world(input, Some(&mut self.app.world))
    }

    /// Load `scene` into the render world for display. Authoring components are
    /// canonicalized to descriptor-id form and instantiated. Meshes are hydrated
    /// from the real import cache when available; missing meshes stay missing.
    /// Cameras authored in the scene are disabled so the editor camera drives the
    /// view.
    ///
    /// Intended to be called once after construction; it adds entities and does
    /// not clear a previously loaded scene. Use [`reload_world`](Self::reload_world)
    /// to replace the current world.
    pub fn set_world(&mut self, scene: &NodeFile) -> Result<(), String> {
        self.load_world(scene, WorldCameraMode::Editor)
    }

    fn load_world(&mut self, scene: &NodeFile, camera_mode: WorldCameraMode) -> Result<(), String> {
        let canonical = {
            let registry = self
                .app
                .world
                .get_resource::<NodeComponentRegistry>()
                .ok_or("node component registry is not registered")?;
            let (canonical, _warnings) = canonicalize_node_file(scene, registry, false);
            canonical
        };
        let result = load_node_file_into_world_with_sources(&mut self.app.world, &canonical)
            .map_err(|err| format!("world load failed: {err}"))?;
        // Remember which entity came from which authoring node so a viewport pick
        // can resolve back to the id `Scene.Selection.Set` matches against.
        for (node_id, entity) in &result.source_entities {
            self.entity_to_node.insert(*entity, node_id.to_string());
        }
        // Track the spawned entities so the next reload can clear exactly them.
        self.world_entities.extend(result.load.all_entities);
        preload_viewport_asset_handles(&self.app.world);
        if let Some(cache) = self.mesh_cache_dir.clone() {
            hydrate_mesh_assets(&mut self.app.world, |id| {
                std::fs::read(cache.join(format!("{id}.bin"))).ok()
            });
        }
        // Materials never reach the viewport through the runtime catalog (a
        // fresh project has none), so resolve their bytes directly: the import
        // cache first, then the source file named by `assets.registry`.
        let material_cache = self.mesh_cache_dir.clone();
        let material_root = self.project_root.clone();
        if material_cache.is_some() || material_root.is_some() {
            let texture_cache = material_cache.clone();
            let texture_root = material_root.clone();
            hydrate_material_assets(
                &mut self.app.world,
                |id| {
                    if let Some(cache) = material_cache.as_ref() {
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.bin"))) {
                            return Some(bytes);
                        }
                    }
                    material_root
                        .as_ref()
                        .and_then(|root| read_source_from_registry(root, id))
                },
                // Texture import-cache files use the `.tex` extension (ATEX
                // container); fall back to `.bin`, then the source image named
                // by `assets.registry`. `ImageLoader` decodes ATEX and raw
                // source formats alike, so a single decode path covers both.
                |id| {
                    if let Some(cache) = texture_cache.as_ref() {
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.tex"))) {
                            return Some(bytes);
                        }
                        if let Ok(bytes) = std::fs::read(cache.join(format!("{id}.bin"))) {
                            return Some(bytes);
                        }
                    }
                    texture_root
                        .as_ref()
                        .and_then(|root| read_source_from_registry(root, id))
                },
            );
        }
        if camera_mode == WorldCameraMode::Editor {
            self.disable_world_cameras();
        }
        Ok(())
    }

    fn viewport_asset_status(&self) -> ViewportAssetStatus {
        viewport_asset_status(&self.app.world)
    }

    /// Clear the previously loaded scene and load `scene` in its place,
    /// preserving the persistent editor camera. This is the reflect path used
    /// after inspector edits (and per play-mode frame): it re-shows the current
    /// scene without rebuilding the `App`, so there is no GPU device or
    /// frame-target churn.
    pub fn reload_world(&mut self, scene: &NodeFile) -> Result<(), String> {
        self.reload_world_with_camera_mode(scene, WorldCameraMode::Editor)
    }

    /// Replace the current display world for Play View. Authored cameras remain
    /// enabled so the runtime/game camera stack, not the editor camera, drives
    /// rendering.
    pub fn reload_runtime_world(&mut self, scene: &NodeFile) -> Result<(), String> {
        self.reload_world_with_camera_mode(scene, WorldCameraMode::Runtime)
    }

    fn reload_world_with_camera_mode(
        &mut self,
        scene: &NodeFile,
        camera_mode: WorldCameraMode,
    ) -> Result<(), String> {
        // Despawn only the entities spawned by the previous load. The editor
        // camera (spawned in `new`) is never tracked here, so it survives.
        for entity in std::mem::take(&mut self.world_entities) {
            // `despawn` is a no-op on an already-dead entity (e.g. a child
            // despawned together with its parent), so this never double-frees.
            self.app.world.despawn(entity);
        }
        // The pick map is keyed by the entities we just cleared; rebuild it from
        // the fresh load rather than carrying stale ids.
        self.entity_to_node.clear();
        self.load_world(scene, camera_mode)
    }

    /// Number of entities tracked from the current world load. Test-support for
    /// asserting `reload_world` clears rather than accumulates; unused by the
    /// binary itself.
    #[allow(dead_code)]
    pub fn world_entity_count(&self) -> usize {
        self.world_entities.len()
    }

    /// Number of current world entities with an actually loaded mesh. Excludes
    /// persistent editor-only grid/gizmo meshes by checking only tracked world
    /// entities.
    #[allow(dead_code)]
    pub fn loaded_world_mesh_count(&self) -> usize {
        self.world_entities
            .iter()
            .filter(|entity| {
                self.app
                    .world
                    .get_component::<MeshFilter>(**entity)
                    .and_then(|filter| filter.mesh.get())
                    .is_some()
            })
            .count()
    }

    /// Disable every `Camera3D` except the editor camera, so the editor view is
    /// the only one rendered (the scene's own cameras are for play, not editing).
    fn disable_world_cameras(&mut self) {
        let others: Vec<Entity> = self
            .app
            .world
            .iter_all_instances::<Camera3D>()
            .iter()
            .map(|(entity, _)| *entity)
            .filter(|entity| *entity != self.camera)
            .collect();
        for entity in others {
            if let Some(camera) = self.app.world.get_component_mut::<Camera3D>(entity) {
                camera.enabled = false;
            }
        }
    }

    /// Test support for direct 3D camera assertions. Production input must go
    /// through the view-level methods so 2D worlds use the 2D editor camera.
    #[cfg(test)]
    pub fn camera(&mut self) -> &mut EditorCamera {
        &mut self.editor_camera
    }

    /// Pick the node under viewport pixel `(x, y)` (logical pixels, origin
    /// top-left) by casting the editor-camera ray against every renderable
    /// entity's world-space bounds. Returns the authoring node id of the nearest
    /// hit, or `None` when the ray misses all geometry.
    ///
    /// This is the left-click selection path: the shell maps the returned id
    /// straight to `Scene.Selection.Set`. No GPU is required — it reads world
    /// transforms and mesh bounds, so it works on the headless/no-adapter path.
    pub fn pick_node_at(&self, x: f32, y: f32) -> Option<String> {
        // 2D surfaces have no mesh geometry to ray-cast; pick sprites and
        // tilemaps in screen space against the editor 2D camera instead.
        if self.has_2d_editor_surface() {
            return self.pick_node_at_2d(x, y);
        }

        let (origin, dir) = self.camera_ray(x, y);
        if dir == Vec3::ZERO {
            return None;
        }

        // Snapshot (entity, local AABB) for every entity with a loaded mesh,
        // releasing the world borrow before we query transforms below.
        let candidates: Vec<(Entity, [f32; 3], [f32; 3])> = self
            .app
            .world
            .iter_all_instances::<MeshFilter>()
            .iter()
            .filter_map(|(entity, filter)| {
                // The gizmo axis-handles and the ground grid carry meshes too;
                // never pick the editor overlays.
                if self.gizmo_axes.contains(entity) || *entity == self.grid_entity {
                    return None;
                }
                filter
                    .mesh
                    .get()
                    .map(|mesh| (*entity, mesh.bounds.min, mesh.bounds.max))
            })
            .collect();

        let mut nearest: Option<(f32, Entity)> = None;
        for (entity, local_min, local_max) in candidates {
            let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity) else {
                continue;
            };
            if let Some(t) = ray_aabb_world(origin, dir, local_min, local_max, transform) {
                if nearest.map_or(true, |(best, _)| t < best) {
                    nearest = Some((t, entity));
                }
            }
        }

        let (_, entity) = nearest?;
        self.entity_to_node.get(&entity).cloned()
    }

    /// Build the world-space ray (origin, normalized direction) through viewport
    /// pixel `(x, y)`, unprojecting through the editor camera's view-projection.
    fn camera_ray(&self, x: f32, y: f32) -> (Vec3, Vec3) {
        let width = self.width.max(1) as f32;
        let height = self.height.max(1) as f32;
        let aspect = width / height;
        // Match the projection the renderer uses, substituting the live aspect so
        // the ray agrees with what is on screen even between aspect updates.
        let projection = match self.app.world.get_component::<Camera3D>(self.camera) {
            Some(camera) => match &camera.projection {
                Projection::Perspective {
                    fov_y, near, far, ..
                } => Mat4::perspective_rh(*fov_y, aspect, *near, *far),
                _ => camera.projection_matrix(),
            },
            None => Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, aspect, 0.1, 1000.0),
        };
        camera_ray_through_pixel(
            &self.editor_camera.global_transform(),
            projection,
            width,
            height,
            x,
            y,
        )
    }

    /// Pick the 2D node under render-buffer pixel `(x, y)` by unprojecting the
    /// point through the editor 2D camera into world space and hit-testing it
    /// against every visible sprite and tilemap. Returns the authoring node id
    /// of the visually-topmost hit (highest `(sort_layer, order)` in the shared
    /// sprite/tilemap draw-order namespace, entity id breaking ties), or `None`
    /// on a miss.
    ///
    /// The editor 2D camera's zoom is configured during `render`; unit tests
    /// call `configure_editor_camera_2d` directly before picking so the
    /// projection here agrees with what is on screen.
    fn pick_node_at_2d(&self, x: f32, y: f32) -> Option<String> {
        let camera = self
            .app
            .world
            .get_component::<acacia_sprite::Camera2D>(self.editor_camera_2d)
            .copied()?;
        let cam_position = self.camera2d_position(self.editor_camera_2d);
        let screen = acacia_sprite::ScreenSize {
            width: self.width,
            height: self.height,
        };
        let ppu = self
            .app
            .world
            .get_resource::<acacia_sprite::PixelsPerUnit>()
            .copied()
            .unwrap_or_default();
        let world_pt =
            acacia_sprite::screen_to_world(&camera, cam_position, Vec2::new(x, y), &screen, &ppu);

        // Topmost-wins: track the hit with the largest draw-order key. The key
        // mirrors the sprite/tilemap sort encoding (layer, then order) so the
        // entity that renders on top is the one that picks; the entity id is the
        // final, deterministic tiebreak.
        let mut best: Option<(Pick2dKey, Entity)> = None;
        let mut consider = |key: Pick2dKey, entity: Entity| {
            if best.map_or(true, |(best_key, _)| key > best_key) {
                best = Some((key, entity));
            }
        };

        for (entity, renderer) in self
            .app
            .world
            .iter_all_instances::<acacia_sprite::SpriteRenderer2D>()
        {
            if !renderer.is_visible() || !self.entity_to_node.contains_key(&entity) {
                continue;
            }
            let Some(transform) = self.app.world.get_component::<GlobalTransform2D>(entity) else {
                continue;
            };
            let Some(sprite) = self.resolve_pick_sprite(entity, renderer) else {
                continue;
            };
            // Effective pivot follows the render path: the asset's baked pivot
            // when `FLAG_USE_ASSET_PIVOT` is set, else the renderer override.
            let pivot = if renderer.flags.get(acacia_sprite::FLAG_USE_ASSET_PIVOT) {
                sprite.pivot
            } else {
                renderer.pivot
            };
            let ppu_s = sprite.pixels_per_unit.max(f32::EPSILON);
            let sprite_size_world =
                Vec2::new(sprite.rect.width() / ppu_s, sprite.rect.height() / ppu_s);
            if sprite_world_hit(
                world_pt,
                transform.position,
                transform.rotation,
                transform.scale,
                sprite_size_world,
                pivot,
            ) {
                consider(
                    Pick2dKey::new(renderer.sort_layer, renderer.order_in_layer, entity),
                    entity,
                );
            }
        }

        for (entity, tilemap) in self
            .app
            .world
            .iter_all_instances::<acacia_tilemap::Tilemap>()
        {
            if !self.entity_to_node.contains_key(&entity) {
                continue;
            }
            let Some(transform) = self.app.world.get_component::<GlobalTransform2D>(entity) else {
                continue;
            };
            let Some(tile_size) = self.resolve_pick_tile_size(tilemap) else {
                continue;
            };
            // Tilemaps honour only their transform position (rotation/scale are
            // out of scope per the 2D spec). Hit-testing is cell-precise: only
            // an occupied tile cell counts, so a higher-layer map's empty cells
            // fall through to whatever renders beneath them.
            if tilemap_world_hit(
                world_pt,
                transform.position,
                tilemap,
                tile_size,
                ppu.0.abs().max(f32::EPSILON),
            ) {
                consider(
                    Pick2dKey::new(tilemap.sort_layer, tilemap.sort_order, entity),
                    entity,
                );
            }
        }

        let (_, entity) = best?;
        self.entity_to_node.get(&entity).cloned()
    }

    /// Resolve the effective, loaded sprite for picking, mirroring the render
    /// feature: an `Animator2D` frame override takes precedence over the
    /// renderer's authored sprite, and bare scene handles fall back through the
    /// `AssetServer`'s canonical table / catalog. Returns `None` when the
    /// sprite is not loaded — invisible content must not pick.
    fn resolve_pick_sprite(
        &self,
        entity: Entity,
        renderer: &acacia_sprite::SpriteRenderer2D,
    ) -> Option<std::sync::Arc<acacia_sprite::Sprite>> {
        let handle = self
            .app
            .world
            .get_component::<acacia_sprite::Animator2D>(entity)
            .and_then(|animator| animator.current_sprite())
            .unwrap_or_else(|| renderer.sprite.clone());
        self.resolve_loaded_handle(&handle)
    }

    /// Resolve the tilemap's tile size in pixels through its tileset, mirroring
    /// the render path's canonical-handle fallback. Returns `None` when the
    /// tileset asset is not loaded.
    fn resolve_pick_tile_size(&self, tilemap: &acacia_tilemap::Tilemap) -> Option<glam::UVec2> {
        self.resolve_loaded_handle(&tilemap.tileset)
            .map(|tileset| tileset.tile_size)
    }

    /// Resolve an asset handle to its loaded payload, falling back through the
    /// `AssetServer`'s canonical handle table (or a catalog load) for bare
    /// scene-authored handles. Returns `None` while the asset is unloaded.
    fn resolve_loaded_handle<A: acacia_core::Asset>(
        &self,
        handle: &Handle<A>,
    ) -> Option<std::sync::Arc<A>> {
        if let Some(asset) = handle.get() {
            return Some(asset);
        }
        let server = self.app.world.get_resource::<AssetServer>()?;
        let canonical = server.get_handle::<A>(handle.id()).or_else(|| {
            server
                .has_catalog_entry(handle.id())
                .then(|| server.load::<A>(handle.id()))
        })?;
        canonical.get()
    }

    /// Set the active manipulation tool (translate / rotate / scale).
    pub fn set_gizmo_tool(&mut self, tool: GizmoTool) {
        self.gizmo_tool = tool;
    }

    /// Show or hide the transform gizmo. Hidden in the Select tool so clicks only
    /// pick; shown for Move/Rotate/Scale. Cancels any in-flight drag when hiding.
    pub fn set_gizmo_visible(&mut self, visible: bool) {
        self.gizmo_visible = visible;
        if !visible {
            self.gizmo_drag = None;
        }
    }

    /// Mirror the host's current selection so the gizmo follows it; `None` hides
    /// it. Cheap; pushed from `apply_refresh` when the selection changes.
    pub fn set_selection(&mut self, node_id: Option<String>) {
        self.selected_node = node_id;
    }

    /// The node id the gizmo is currently bound to, if any.
    pub fn selected_node_id(&self) -> Option<&str> {
        self.selected_node.as_deref()
    }

    /// World-space position the gizmo sits at: the selected node's world
    /// transform from the preview world, or `None` when nothing resolvable is
    /// selected.
    fn selected_world_position(&self) -> Option<Vec3> {
        let node_id = self.selected_node.as_deref()?;
        let entity = self
            .entity_to_node
            .iter()
            .find_map(|(entity, id)| (id == node_id).then_some(*entity))?;
        self.app
            .world
            .get_component::<GlobalTransform3D>(entity)
            .map(|t| t.position)
            .or_else(|| {
                self.app
                    .world
                    .get_component::<GlobalTransform2D>(entity)
                    .map(|t| Vec3::new(t.position.x, t.position.y, 0.0))
            })
            .or_else(|| {
                self.app
                    .world
                    .get_component::<LocalTransform2D>(entity)
                    .map(|t| Vec3::new(t.position.x, t.position.y, 0.0))
            })
    }

    /// Frame the selected node in the editor camera. Returns false when no
    /// selected node resolves to a loaded viewport entity.
    pub fn frame_selected(&mut self) -> bool {
        let Some(node_id) = self.selected_node.as_deref() else {
            return false;
        };
        let Some(entity) = self
            .entity_to_node
            .iter()
            .find_map(|(entity, id)| (id == node_id).then_some(*entity))
        else {
            return false;
        };
        let Some(center) = self.selected_world_position() else {
            return false;
        };
        if self.editor_2d_view_active() || self.has_2d_editor_surface() {
            self.editor_camera_2d_position = Vec2::new(center.x, center.y);
            self.seed_editor_camera_2d();
            return true;
        }
        let mesh_bounds = self
            .app
            .world
            .get_component::<MeshFilter>(entity)
            .and_then(|filter| filter.mesh.get())
            .map(|mesh| (mesh.bounds.min, mesh.bounds.max));
        let radius = mesh_bounds
            .map(|(min, max)| {
                let min = Vec3::from_array(min);
                let max = Vec3::from_array(max);
                let extents = (max - min) * 0.5;
                let scale = self
                    .app
                    .world
                    .get_component::<GlobalTransform3D>(entity)
                    .map(|t| t.scale.abs())
                    .unwrap_or(Vec3::ONE);
                (extents * scale).length().max(0.5)
            })
            .unwrap_or(1.0);
        self.editor_camera.frame(center, radius);
        true
    }

    /// Camera parameters in the form the gizmo math wants: eye, look-at target,
    /// and vertical FOV — the same no-roll view the renderer draws with.
    fn gizmo_camera(&self) -> ([f64; 3], [f64; 3], f64) {
        let eye = self.editor_camera.eye();
        let target = self.editor_camera.target();
        let fov = match self.app.world.get_component::<Camera3D>(self.camera) {
            Some(camera) => match camera.projection {
                Projection::Perspective { fov_y, .. } => fov_y as f64,
                _ => std::f64::consts::FRAC_PI_4,
            },
            None => std::f64::consts::FRAC_PI_4,
        };
        (
            [eye.x as f64, eye.y as f64, eye.z as f64],
            [target.x as f64, target.y as f64, target.z as f64],
            fov,
        )
    }

    /// Hit-test the gizmo axis handles at viewport pixel `(x, y)`. Always tests
    /// the straight axis handles (matching the rendered boxes) regardless of the
    /// active tool, so grab zones line up with what is drawn. `GizmoAxis::None`
    /// when no handle is near or nothing is selected.
    pub fn gizmo_axis_at(&self, x: f64, y: f64) -> GizmoAxis {
        if !self.gizmo_visible {
            return GizmoAxis::None;
        }
        let Some(origin) = self.selected_world_position() else {
            return GizmoAxis::None;
        };
        let (eye, target, fov) = self.gizmo_camera();
        gizmo_hit_test(
            origin,
            eye,
            target,
            fov,
            x,
            y,
            self.width,
            self.height,
            GizmoTool::Move,
        )
    }

    /// Hit-test the gizmo at `(x, y)` and, if an axis handle is grabbed, begin a
    /// drag from `start`. Returns true if a drag started — the caller then treats
    /// the gesture as a gizmo drag rather than a camera move or a click-select.
    pub fn try_begin_gizmo_drag(&mut self, x: f64, y: f64, start: TransformValues) -> bool {
        let axis = self.gizmo_axis_at(x, y);
        self.begin_gizmo_drag(axis, x, y, start)
    }

    /// Begin a gizmo drag on `axis`, capturing the start state from the selected
    /// node's local transform `start`. Returns false (no drag) if nothing is
    /// selected or the axis is None.
    pub fn begin_gizmo_drag(
        &mut self,
        axis: GizmoAxis,
        x: f64,
        y: f64,
        start: TransformValues,
    ) -> bool {
        if axis == GizmoAxis::None {
            return false;
        }
        let Some(origin) = self.selected_world_position() else {
            return false;
        };
        let (eye, target, fov) = self.gizmo_camera();
        let axis_dir = axis_unit(axis);
        let start_axis_point = project_mouse_onto_axis(
            x,
            y,
            self.width,
            self.height,
            eye,
            target,
            fov,
            origin,
            axis_dir,
        );
        let start_angle = match project_mouse_onto_plane(
            x,
            y,
            self.width,
            self.height,
            eye,
            target,
            fov,
            origin,
            axis_dir,
        ) {
            Some(point) => angle_in_plane(point - origin, axis_dir),
            None => 0.0,
        };
        let gizmo_scale = gizmo_screen_scale(origin, self.editor_camera.eye());
        self.gizmo_drag = Some(GizmoDrag {
            tool: self.gizmo_tool,
            axis,
            axis_dir,
            origin,
            start_axis_point,
            start_angle,
            start,
            gizmo_scale,
        });
        true
    }

    /// Compute the node's new local transform for mouse position `(x, y)` during
    /// a gizmo drag, or `None` when not dragging. Reads only the camera + the
    /// captured drag start, so it is deterministic and unit-testable.
    pub fn gizmo_drag_to(&self, x: f64, y: f64) -> Option<TransformValues> {
        let drag = self.gizmo_drag.as_ref()?;
        let (eye, target, fov) = self.gizmo_camera();
        let mut result = drag.start;
        match drag.tool {
            GizmoTool::Move => {
                let cur = project_mouse_onto_axis(
                    x,
                    y,
                    self.width,
                    self.height,
                    eye,
                    target,
                    fov,
                    drag.origin,
                    drag.axis_dir,
                );
                let delta = cur - drag.start_axis_point;
                result.position[0] += delta.x;
                result.position[1] += delta.y;
                result.position[2] += delta.z;
            }
            GizmoTool::Scale => {
                let cur = project_mouse_onto_axis(
                    x,
                    y,
                    self.width,
                    self.height,
                    eye,
                    target,
                    fov,
                    drag.origin,
                    drag.axis_dir,
                );
                let moved = (cur - drag.start_axis_point).dot(drag.axis_dir);
                let factor = (1.0 + moved / drag.gizmo_scale.max(1e-3)).max(0.01);
                match drag.axis {
                    GizmoAxis::X => result.scale[0] *= factor,
                    GizmoAxis::Y => result.scale[1] *= factor,
                    GizmoAxis::Z => result.scale[2] *= factor,
                    GizmoAxis::None => {}
                }
            }
            GizmoTool::Rotate => {
                let point = project_mouse_onto_plane(
                    x,
                    y,
                    self.width,
                    self.height,
                    eye,
                    target,
                    fov,
                    drag.origin,
                    drag.axis_dir,
                )?;
                let angle = angle_in_plane(point - drag.origin, drag.axis_dir);
                let delta = angle - drag.start_angle;
                let start_rot = Quat::from_array(drag.start.rotation);
                let rot = (Quat::from_axis_angle(drag.axis_dir, delta) * start_rot).normalize();
                result.rotation = rot.to_array();
            }
        }
        Some(result)
    }

    /// End the current gizmo drag.
    pub fn end_gizmo_drag(&mut self) {
        self.gizmo_drag = None;
    }

    /// Position, size, and show/hide the gizmo axis boxes for the current
    /// selection. Called each frame before the engine tick (mirrors how the
    /// camera transform is pushed) so transform propagation never clobbers it.
    fn update_gizmo(&mut self) {
        let placement = if self.gizmo_visible {
            self.selected_world_position()
                .map(|origin| (origin, gizmo_screen_scale(origin, self.editor_camera.eye())))
        } else {
            None
        };

        for (i, &entity) in self.gizmo_axes.iter().enumerate() {
            match placement {
                Some((origin, scale)) => {
                    let dir = [Vec3::X, Vec3::Y, Vec3::Z][i];
                    let thick = scale * GIZMO_THICKNESS;
                    // Unit cube stretched into a thin bar of length `scale` along
                    // its axis, centred halfway out from the origin.
                    let box_scale = Vec3::ONE * thick + dir * (scale - thick);
                    if let Some(transform) = self
                        .app
                        .world
                        .get_component_mut::<GlobalTransform3D>(entity)
                    {
                        transform.position = origin + dir * (scale * 0.5);
                        transform.rotation = Quat::IDENTITY;
                        transform.scale = box_scale;
                    }
                    if let Some(renderer) = self.app.world.get_component_mut::<MeshRenderer>(entity)
                    {
                        renderer.enabled = true;
                    }
                }
                None => {
                    if let Some(renderer) = self.app.world.get_component_mut::<MeshRenderer>(entity)
                    {
                        renderer.enabled = false;
                    }
                }
            }
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Whether a GPU device was acquired. When false, `render()` returns an
    /// opaque-black placeholder of the correct size.
    pub fn gpu_ready(&self) -> bool {
        self.gpu_ready
    }

    pub fn has_pending_readback(&self) -> bool {
        self.pending_readback.is_some()
    }

    pub fn poll_pending_frame(&mut self) -> Option<Vec<u8>> {
        if !self.gpu_ready || self.pending_readback.is_none() {
            return None;
        }
        let completed = {
            let gpu = self
                .app
                .world
                .get_resource::<GpuDevice>()
                .expect("gpu_ready implies GpuDevice present");
            poll_readback(&mut self.pending_readback, &mut self.last_frame, gpu)
        };
        if completed {
            self.completed_readbacks += 1;
            Some(self.presentable_frame())
        } else {
            None
        }
    }

    fn presentable_frame(&self) -> Vec<u8> {
        let mut frame = self.last_frame.clone();
        if let Some(rect) = self.editor_2d_view_rect() {
            draw_editor_2d_grid(&mut frame, self.width, self.height, rect);
        }
        frame
    }

    /// Render one frame from the current editor camera and return the last
    /// completed pixels as tightly packed RGBA8.
    pub fn render(&mut self) -> Vec<u8> {
        self.render_with_surface(RenderSurface::Editor)
    }

    /// Render one Play View frame from the runtime/authored camera stack. Editor
    /// camera, grid, and gizmo overlays are disabled for this frame.
    pub fn render_runtime(&mut self) -> Vec<u8> {
        self.render_with_surface(RenderSurface::Runtime)
    }

    pub fn runtime_camera_status(&self) -> String {
        let output = format!(
            "{}x{} ({:.2}:1)",
            self.width,
            self.height,
            self.width as f32 / self.height.max(1) as f32
        );
        if let Some((entity, camera, position)) = self.active_camera2d() {
            return format!(
                "Camera2D {entity:?} | pos ({:.2}, {:.2}) | priority {} | zoom {:.2} | output {output}",
                position.x, position.y, camera.priority, camera.zoom
            );
        }
        if let Some((entity, camera)) = self.active_camera3d() {
            let rect = camera.viewport.pixel_rect(self.width, self.height);
            return format!(
                "Camera3D {entity:?} | priority {} | {} | viewport {}x{} | output {output}",
                camera.priority,
                projection_status(&camera.projection),
                rect.width,
                rect.height
            );
        }
        let camera2d_count = self
            .app
            .world
            .iter_all_instances::<acacia_sprite::Camera2D>()
            .len();
        let camera3d_count = self
            .app
            .world
            .iter_all_instances::<Camera3D>()
            .iter()
            .filter(|(entity, _)| *entity != self.camera)
            .count();
        format!(
            "No enabled runtime camera | Camera2D {camera2d_count} | Camera3D {camera3d_count} | output {output}"
        )
    }

    fn active_camera2d(&self) -> Option<(Entity, acacia_sprite::Camera2D, Vec2)> {
        self.active_runtime_camera2d()
    }

    fn has_2d_editor_surface(&self) -> bool {
        self.active_runtime_camera2d().is_some()
            || !self
                .app
                .world
                .iter_all_instances::<acacia_sprite::SpriteRenderer2D>()
                .is_empty()
            || !self
                .app
                .world
                .iter_all_instances::<acacia_tilemap::Tilemap>()
                .is_empty()
    }

    fn editor_2d_view_active(&self) -> bool {
        self.app
            .world
            .get_component::<acacia_sprite::Camera2D>(self.editor_camera_2d)
            .is_some_and(|camera| camera.enabled)
    }

    fn active_runtime_camera2d(&self) -> Option<(Entity, acacia_sprite::Camera2D, Vec2)> {
        self.app
            .world
            .iter_all_instances::<acacia_sprite::Camera2D>()
            .into_iter()
            .filter(|(entity, camera)| *entity != self.editor_camera_2d && camera.enabled)
            .max_by_key(|(_, camera)| camera.priority)
            .map(|(entity, camera)| {
                let position = self.camera2d_position(entity);
                (entity, *camera, position)
            })
    }

    fn camera2d_position(&self, entity: Entity) -> Vec2 {
        self.app
            .world
            .get_component::<GlobalTransform2D>(entity)
            .map(|transform| transform.position)
            .or_else(|| {
                self.app
                    .world
                    .get_component::<LocalTransform2D>(entity)
                    .map(|transform| transform.position)
            })
            .unwrap_or(Vec2::ZERO)
    }

    fn pixels_per_unit(&self) -> f32 {
        self.app
            .world
            .get_resource::<acacia_sprite::PixelsPerUnit>()
            .copied()
            .unwrap_or_default()
            .0
            .abs()
            .max(f32::EPSILON)
    }

    fn seed_editor_camera_2d(&mut self) {
        if self.editor_camera_2d_world_height.is_some() {
            return;
        }

        let ppu = self.pixels_per_unit();
        if let Some((_, camera, position)) = self.active_runtime_camera2d() {
            let zoom = camera.zoom.abs().max(f32::EPSILON);
            self.editor_camera_2d_position = position;
            self.editor_camera_2d_world_height = Some(self.height.max(1) as f32 / (ppu * zoom));
        } else {
            self.editor_camera_2d_position = Vec2::ZERO;
            self.editor_camera_2d_world_height =
                Some(self.height.max(1) as f32 / (ppu * EDITOR_CAMERA_2D_FALLBACK_ZOOM));
        }
    }

    fn configure_editor_camera_2d(&mut self) {
        if !self.has_2d_editor_surface() {
            self.disable_editor_camera_2d();
            return;
        }

        self.seed_editor_camera_2d();
        let ppu = self.pixels_per_unit();
        let world_height = self
            .editor_camera_2d_world_height
            .unwrap_or_else(|| self.height.max(1) as f32 / (ppu * EDITOR_CAMERA_2D_FALLBACK_ZOOM))
            .max(f32::EPSILON);
        let zoom = self.height.max(1) as f32 / (ppu * world_height);
        let background = self
            .active_runtime_camera2d()
            .map(|(_, camera, _)| camera.background_color)
            .unwrap_or(EDITOR_CAMERA_CLEAR_COLOR);

        if let Some(camera) = self
            .app
            .world
            .get_component_mut::<acacia_sprite::Camera2D>(self.editor_camera_2d)
        {
            camera.enabled = true;
            camera.priority = 10_000;
            camera.zoom = zoom;
            camera.background_color = background;
        }
        if let Some(transform) = self
            .app
            .world
            .get_component_mut::<GlobalTransform2D>(self.editor_camera_2d)
        {
            transform.position = self.editor_camera_2d_position;
            transform.rotation = 0.0;
            transform.scale = Vec2::ONE;
        }
    }

    fn disable_editor_camera_2d(&mut self) {
        if let Some(camera) = self
            .app
            .world
            .get_component_mut::<acacia_sprite::Camera2D>(self.editor_camera_2d)
        {
            camera.enabled = false;
        }
    }

    fn editor_2d_view_rect(&self) -> Option<acacia_sprite::Rect2> {
        let camera = self
            .app
            .world
            .get_component::<acacia_sprite::Camera2D>(self.editor_camera_2d)
            .copied()?;
        if !camera.enabled {
            return None;
        }
        let position = self
            .app
            .world
            .get_component::<GlobalTransform2D>(self.editor_camera_2d)
            .map(|transform| transform.position)?;
        let screen = acacia_sprite::ScreenSize {
            width: self.width,
            height: self.height,
        };
        let ppu = self
            .app
            .world
            .get_resource::<acacia_sprite::PixelsPerUnit>()
            .copied()
            .unwrap_or_default();
        Some(acacia_sprite::viewport_rect(
            &camera, position, &screen, &ppu,
        ))
    }

    pub fn orbit_view(&mut self, dx: f32, dy: f32) {
        if !self.has_2d_editor_surface() {
            self.editor_camera.orbit(dx, dy);
        }
    }

    pub fn pan_view(&mut self, dx: f32, dy: f32) {
        if self.has_2d_editor_surface() {
            self.configure_editor_camera_2d();
            self.pan_editor_camera_2d(dx, dy);
        } else {
            self.editor_camera.pan(dx, dy);
        }
    }

    pub fn look_view(&mut self, dx: f32, dy: f32) {
        if !self.has_2d_editor_surface() {
            self.editor_camera.look(dx, dy);
        }
    }

    pub fn zoom_view(&mut self, delta: f32) {
        if self.has_2d_editor_surface() {
            self.configure_editor_camera_2d();
            self.zoom_editor_camera_2d(delta);
        } else {
            self.editor_camera.zoom(delta);
        }
    }

    pub fn fly_view(&mut self, dir: Vec3, dt: f32) {
        if !self.has_2d_editor_surface() {
            self.editor_camera.fly(dir, dt);
        }
    }

    fn pan_editor_camera_2d(&mut self, dx: f32, dy: f32) {
        let Some(rect) = self.editor_2d_view_rect() else {
            return;
        };
        let world_per_pixel = rect.height() / self.height.max(1) as f32;
        self.editor_camera_2d_position.x -= dx * world_per_pixel;
        self.editor_camera_2d_position.y += dy * world_per_pixel;
    }

    fn zoom_editor_camera_2d(&mut self, delta: f32) {
        self.seed_editor_camera_2d();
        let factor = (-delta * ZOOM_SENSITIVITY).exp();
        let current = self
            .editor_camera_2d_world_height
            .unwrap_or_else(|| {
                self.height.max(1) as f32
                    / (self.pixels_per_unit() * EDITOR_CAMERA_2D_FALLBACK_ZOOM)
            })
            .max(1.0e-4);
        self.editor_camera_2d_world_height = Some((current * factor).clamp(0.01, 100_000.0));
    }

    pub fn frame_origin(&mut self) {
        if self.editor_2d_view_active() || self.has_2d_editor_surface() {
            self.editor_camera_2d_position = Vec2::ZERO;
            self.editor_camera_2d_world_height = Some(10.0);
        } else {
            self.editor_camera.frame(Vec3::ZERO, 5.0);
        }
    }

    fn active_camera3d(&self) -> Option<(Entity, Camera3D)> {
        self.app
            .world
            .iter_all_instances::<Camera3D>()
            .into_iter()
            .filter(|(entity, camera)| *entity != self.camera && camera.enabled)
            .max_by_key(|(_, camera)| camera.priority)
            .map(|(entity, camera)| (entity, camera.clone()))
    }

    fn render_with_surface(&mut self, surface: RenderSurface) -> Vec<u8> {
        // Once a tick has panicked the world is left mid-unwind; do not keep
        // driving it (per `App::update_guarded`'s contract). Freeze on a blank
        // frame rather than re-ticking a corrupted `App` every frame.
        if self.poisoned {
            return self.last_frame.clone();
        }

        match surface {
            RenderSurface::Editor => {
                self.configure_editor_camera_2d();
                // Push the editor camera's current pose and aspect onto the
                // camera entity. Its high priority makes World View independent
                // from authored runtime cameras.
                let transform = self.editor_camera.global_transform();
                let aspect = self.width as f32 / self.height.max(1) as f32;
                let clear_color = acacia_sprite::active_camera2d_background(&self.app.world)
                    .unwrap_or(EDITOR_CAMERA_CLEAR_COLOR);
                if let Some(camera) = self.app.world.get_component_mut::<Camera3D>(self.camera) {
                    camera.enabled = true;
                    if let Projection::Perspective { aspect: a, .. } = &mut camera.projection {
                        *a = aspect;
                    }
                    camera.clear_mode = CameraClearMode::SolidColor;
                    camera.clear_color = clear_color;
                }
                if let Some(global) = self
                    .app
                    .world
                    .get_component_mut::<GlobalTransform3D>(self.camera)
                {
                    *global = transform;
                }
                self.set_editor_overlay_renderers(true);
                // Push the selection gizmo onto its axis-box entities before the
                // tick, so transform propagation leaves overlay transforms intact.
                self.update_gizmo();
            }
            RenderSurface::Runtime => {
                self.disable_editor_camera_2d();
                if let Some(camera) = self.app.world.get_component_mut::<Camera3D>(self.camera) {
                    camera.enabled = false;
                }
                self.set_editor_overlay_renderers(false);
            }
        }

        // FrameTarget is consumed by render_pipeline_system as a world resource.
        self.app.world.insert_resource(self.target.clone());
        // Instrument the editor's own frame so the profiler panel's Spans column
        // shows real sub-frame regions (engine tick vs CPU readback). These are
        // main-thread spans drained by `profiler_finalize` on the next tick.
        {
            let _span = acacia_profiler::scope::ScopeGuard::new("engine_update");
            if let Err(panic) = self.app.update_guarded() {
                tracing::error!(
                    target: "viewport",
                    "engine tick panicked, freezing viewport: {}",
                    panic.message
                );
                // Stop driving the corrupted world on subsequent frames.
                self.poisoned = true;
                return opaque_black(self.width, self.height);
            }
        }

        if !self.gpu_ready {
            self.last_frame = opaque_black(self.width, self.height);
            return self.last_frame.clone();
        }

        let width = self.width;
        let height = self.height;
        let completed = {
            let (app, pending_readback, last_frame) =
                (&self.app, &mut self.pending_readback, &mut self.last_frame);
            let gpu = app
                .world
                .get_resource::<GpuDevice>()
                .expect("gpu_ready implies GpuDevice present");
            let textures = app
                .world
                .get_resource::<TextureStore>()
                .expect("GpuPlugin inserts TextureStore");
            let texture = textures
                .texture(self.target.texture)
                .expect("frame target texture must be live");
            let _span = acacia_profiler::scope::ScopeGuard::new("gpu_readback");
            let completed = poll_readback(pending_readback, last_frame, gpu);
            if pending_readback.is_none() {
                *pending_readback = Some(start_texture_readback(gpu, texture, width, height));
            }
            completed
        };
        if completed {
            self.completed_readbacks += 1;
        }
        self.presentable_frame()
    }

    fn set_editor_overlay_renderers(&mut self, visible: bool) {
        let grid_visible = visible && !self.editor_2d_view_active();
        if let Some(renderer) = self
            .app
            .world
            .get_component_mut::<MeshRenderer>(self.grid_entity)
        {
            renderer.enabled = grid_visible;
        }
        for entity in self.gizmo_axes {
            if let Some(renderer) = self.app.world.get_component_mut::<MeshRenderer>(entity) {
                renderer.enabled = false;
            }
        }
    }

    /// Wait up to `timeout` for the currently pending GPU readback, returning
    /// the accepted frame when the readback contained presentable pixels. Used
    /// by explicit captures and smoke tests; the live UI keeps the async path.
    pub fn wait_for_pending_readback(&mut self, timeout: Duration) -> Option<Vec<u8>> {
        if !self.gpu_ready || self.pending_readback.is_none() {
            return None;
        }
        let completed = {
            let gpu = self
                .app
                .world
                .get_resource::<GpuDevice>()
                .expect("gpu_ready implies GpuDevice present");
            if gpu
                .device()
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(timeout),
                })
                .is_err()
            {
                return None;
            }
            finish_ready_readback(&mut self.pending_readback, &mut self.last_frame)
        };
        if completed {
            self.completed_readbacks += 1;
            Some(self.presentable_frame())
        } else {
            None
        }
    }

    /// Build a profiler snapshot from the live engine's ring buffer.
    ///
    /// `selected` pins the detail view to a specific frame number; `None` follows
    /// the latest frame. Reads `ProfilerStateRes` straight from the world after
    /// `render()` has advanced the frame, mirroring the `GpuDevice`/`TextureStore`
    /// reads in `render()`.
    pub fn profiler_snapshot(&self, selected: Option<u64>) -> ProfilerSnapshot {
        match self.app.world.get_resource::<ProfilerStateRes>() {
            Some(state) => state.0.snapshot(selected, MAX_PROFILER_SUMMARIES),
            None => ProfilerSnapshot {
                summaries: Vec::new(),
                selected_detail: None,
            },
        }
    }

    pub fn debug_stats(&self) -> ViewportDebugStats {
        let world = &self.app.world;
        let server = world.get_resource::<AssetServer>();
        let asset_status = self.viewport_asset_status();
        let mut stats = ViewportDebugStats {
            cameras_2d: world.iter_all_instances::<acacia_sprite::Camera2D>().len(),
            global_transforms_2d: world
                .iter_all_instances::<acacia_ecs::GlobalTransform2D>()
                .len(),
            collected_sprites: acacia_sprite::collect_sprites(world).sprites.len(),
            prepared_tilemaps: world
                .get_resource::<acacia_tilemap::TilemapPreparedFrame>()
                .map(|frame| frame.len())
                .unwrap_or_default(),
            sprite_render_resources: world
                .get_resource::<acacia_sprite::SpriteRenderResources>()
                .is_some(),
            sprite_view_buffer: world
                .get_resource::<acacia_sprite::view_uniform::SpriteViewBuffer>()
                .is_some(),
            sprite_prepared_frame: world
                .get_resource::<acacia_sprite::SpritePreparedFrame>()
                .is_some(),
            sprite_instance_buffer: world
                .get_resource::<acacia_sprite::SpriteInstanceBuffer>()
                .is_some(),
            tilemap_render_resources: world
                .get_resource::<acacia_tilemap::TilemapRenderResources>()
                .is_some(),
            fullscreen_pipeline: world
                .get_resource::<acacia_material::FullscreenPipelineRes>()
                .is_some(),
            asset_preload_sprites: asset_status.sprites,
            asset_preload_anim_clips: asset_status.anim_clips,
            asset_preload_tilesets: asset_status.tilesets,
            asset_preload_tile_data: asset_status.tile_data,
            asset_loading: asset_status.loading,
            asset_failed: asset_status.failed,
            asset_missing: asset_status.missing,
            readback_pending: self.pending_readback.is_some(),
            completed_readbacks: self.completed_readbacks,
            ..Default::default()
        };
        if let Some(frame) = world.get_resource::<acacia_sprite::SpritePreparedFrame>() {
            stats.prepared_sprites = frame.sprites.len();
            stats.prepared_atlases = frame.atlases.len();
            stats.prepared_placeholder_atlases = frame
                .atlases
                .iter()
                .filter(|atlas| atlas.texture == TextureHandle::PLACEHOLDER)
                .count();
            stats.prepared_alpha_max = frame
                .sprites
                .iter()
                .map(|sprite| sprite.instance.color[3])
                .max()
                .unwrap_or_default();
            if let Some(sprite) = frame.sprites.first() {
                stats.first_sprite_x = sprite.instance.affine2_row0[2];
                stats.first_sprite_y = sprite.instance.affine2_row1[2];
            }
            if let Some(textures) = world.get_resource::<TextureStore>() {
                stats.prepared_viewable_atlases = frame
                    .atlases
                    .iter()
                    .filter(|atlas| textures.view(atlas.texture).is_ok())
                    .count();
            }
        }
        if let Some(frame) = world.get_resource::<acacia_tilemap::TilemapPreparedFrame>() {
            stats.prepared_tile_cells = frame
                .tilemaps
                .iter()
                .map(|tilemap| tilemap.visible_cell_count())
                .sum();
            stats.prepared_nonzero_tiles = frame
                .tilemaps
                .iter()
                .flat_map(|tilemap| tilemap.tile_buffer.iter())
                .filter(|tile| **tile != 0)
                .count();
            stats.prepared_tile_atlases = frame
                .tilemaps
                .iter()
                .filter(|tilemap| tilemap.atlas_texture.is_some())
                .count();
            if let Some(textures) = world.get_resource::<TextureStore>() {
                stats.prepared_tile_viewable_atlases = frame
                    .tilemaps
                    .iter()
                    .filter_map(|tilemap| tilemap.atlas_texture)
                    .filter(|texture| textures.view(*texture).is_ok())
                    .count();
            }
        }

        for (_, renderer) in world.iter_all_instances::<acacia_sprite::SpriteRenderer2D>() {
            stats.sprite_renderers += 1;
            let id = renderer.sprite.id();
            if server.is_some_and(|server| server.has_catalog_entry(id)) {
                stats.sprite_catalog_hits += 1;
            }
            let loaded = renderer.sprite.get().is_some()
                || server
                    .and_then(|server| server.get_handle::<acacia_sprite::Sprite>(id))
                    .and_then(|handle| handle.get())
                    .is_some();
            if loaded {
                stats.sprite_loaded += 1;
            }
        }

        for (_, tilemap) in world.iter_all_instances::<acacia_tilemap::Tilemap>() {
            stats.tilemaps += 1;
            let tileset_id = tilemap.tileset.id();
            if server.is_some_and(|server| server.has_catalog_entry(tileset_id)) {
                stats.tile_catalog_hits += 1;
            }
            let loaded = tilemap.tileset.get().is_some()
                || server
                    .and_then(|server| server.get_handle::<acacia_tilemap::Tileset>(tileset_id))
                    .and_then(|handle| handle.get())
                    .is_some();
            if loaded {
                stats.tile_loaded += 1;
            }
        }
        stats
    }

    /// Enable or disable per-frame profiler collection (the panel's "Profiling"
    /// toggle). When off, `profiler_finalize` skips collection and the ring buffer
    /// freezes at its last captured frame.
    pub fn set_profiling_enabled(&mut self, on: bool) {
        if let Some(config) = self.app.world.get_resource_mut::<ProfilerConfigRes>() {
            config.0.enabled = on;
        }
    }

    /// Export the captured frames as a Chrome/Perfetto trace JSON string.
    pub fn export_trace(&self) -> String {
        match self.app.world.get_resource::<ProfilerStateRes>() {
            Some(state) => export_chrome_trace(&state.0),
            None => String::new(),
        }
    }

    /// Recreate the frame target at a new size, destroying the old texture to
    /// avoid leaking. The render pipeline derives its viewport from the frame
    /// target each frame, so no separate graph resize is needed.
    pub fn resize(&mut self, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if width == self.width && height == self.height {
            return;
        }

        // Drop the old target's texture from the store before replacing it.
        if let Some(textures) = self.app.world.get_resource_mut::<TextureStore>() {
            let _ = textures.destroy(self.target.texture);
        }

        let previous = std::mem::take(&mut self.last_frame);
        let previous_width = self.width;
        let previous_height = self.height;

        self.width = width;
        self.height = height;
        self.app
            .world
            .insert_resource(acacia_sprite::ScreenSize { width, height });
        self.target = create_frame_target(&mut self.app.world, width, height);
        self.last_frame =
            contain_rgba_nearest(&previous, previous_width, previous_height, width, height)
                .unwrap_or_else(|| opaque_black(width, height));
        self.pending_readback = None;
    }
}

fn poll_readback(
    pending_readback: &mut Option<PendingViewportReadback>,
    last_frame: &mut Vec<u8>,
    gpu: &GpuDevice,
) -> bool {
    if pending_readback.is_none() {
        return false;
    }
    gpu.device()
        .poll(wgpu::PollType::Poll)
        .expect("device poll");
    finish_ready_readback(pending_readback, last_frame)
}

fn finish_ready_readback(
    pending_readback: &mut Option<PendingViewportReadback>,
    last_frame: &mut Vec<u8>,
) -> bool {
    let Some(pending) = pending_readback.as_ref() else {
        return false;
    };
    let status = pending.receiver.try_recv();
    match status {
        Ok(Ok(())) => {
            let pending = pending_readback.take().expect("pending readback");
            if let Some(frame) = finish_texture_readback(pending) {
                *last_frame = frame;
                true
            } else {
                false
            }
        }
        Ok(Err(err)) => {
            tracing::warn!(target: "viewport", "gpu readback failed: {err}");
            *pending_readback = None;
            false
        }
        Err(TryRecvError::Disconnected) => {
            tracing::warn!(target: "viewport", "gpu readback channel disconnected");
            *pending_readback = None;
            false
        }
        Err(TryRecvError::Empty) => false,
    }
}

fn start_texture_readback(
    gpu: &GpuDevice,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> PendingViewportReadback {
    const BYTES_PER_PIXEL: u32 = 4;
    const ALIGN: u32 = 256;

    let unpadded_bytes_per_row = width * BYTES_PER_PIXEL;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(ALIGN) * ALIGN;

    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("editor_viewport_async_readback"),
        size: (padded_bytes_per_row * height) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("editor_viewport_async_readback"),
        });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (sender, receiver) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });

    PendingViewportReadback {
        staging,
        receiver,
        height,
        padded_bytes_per_row,
        unpadded_bytes_per_row,
    }
}

fn finish_texture_readback(pending: PendingViewportReadback) -> Option<Vec<u8>> {
    let slice = pending.staging.slice(..);
    let mapped = slice.get_mapped_range();
    let mut out = Vec::with_capacity((pending.unpadded_bytes_per_row * pending.height) as usize);
    for row in 0..pending.height as usize {
        let start = row * pending.padded_bytes_per_row as usize;
        let end = start + pending.unpadded_bytes_per_row as usize;
        out.extend_from_slice(&mapped[start..end]);
    }
    drop(mapped);
    pending.staging.unmap();
    if is_debug_magenta_contaminated(&out) || is_transparent_frame(&out) {
        None
    } else {
        Some(out)
    }
}

#[cfg(test)]
fn is_debug_magenta_frame(bytes: &[u8]) -> bool {
    let mut total = 0usize;
    let mut magenta = 0usize;
    for px in bytes.chunks_exact(4) {
        total += 1;
        if px[0] >= 240 && px[1] <= 16 && px[2] >= 240 && px[3] >= 240 {
            magenta += 1;
        }
    }
    total > 0 && magenta * 100 >= total * 98
}

fn is_debug_magenta_contaminated(bytes: &[u8]) -> bool {
    let mut total = 0usize;
    let mut magenta = 0usize;
    for px in bytes.chunks_exact(4) {
        total += 1;
        if px[0] >= 240 && px[1] <= 16 && px[2] >= 240 && px[3] >= 240 {
            magenta += 1;
        }
    }
    total > 0 && magenta * 100 >= total * 5
}

fn is_transparent_frame(bytes: &[u8]) -> bool {
    let mut total = 0usize;
    for px in bytes.chunks_exact(4) {
        total += 1;
        if px[3] > 4 {
            return false;
        }
    }
    total > 0
}

fn contain_rgba_nearest(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    target_width: u32,
    target_height: u32,
) -> Option<Vec<u8>> {
    if source_width == 0 || source_height == 0 || target_width == 0 || target_height == 0 {
        return None;
    }
    if source.len() != (source_width as usize * source_height as usize * 4) {
        return None;
    }

    let target_is_wider =
        target_width as u64 * source_height as u64 > target_height as u64 * source_width as u64;
    let (fit_width, fit_height) = if target_is_wider {
        (
            ((target_height as u64 * source_width as u64) / source_height as u64)
                .max(1)
                .min(target_width as u64) as u32,
            target_height,
        )
    } else {
        (
            target_width,
            ((target_width as u64 * source_height as u64) / source_width as u64)
                .max(1)
                .min(target_height as u64) as u32,
        )
    };
    let offset_x = (target_width - fit_width) / 2;
    let offset_y = (target_height - fit_height) / 2;

    let mut out = vec![0; target_width as usize * target_height as usize * 4];
    for px in out.chunks_exact_mut(4) {
        px.copy_from_slice(&[0, 0, 0, 255]);
    }
    for y in 0..fit_height {
        let sy = (y as u64 * source_height as u64 / fit_height as u64) as usize;
        for x in 0..fit_width {
            let sx = (x as u64 * source_width as u64 / fit_width as u64) as usize;
            let src = (sy * source_width as usize + sx) * 4;
            let dst =
                ((y + offset_y) as usize * target_width as usize + (x + offset_x) as usize) * 4;
            out[dst..dst + 4].copy_from_slice(&source[src..src + 4]);
        }
    }
    Some(out)
}

/// Create an editor-viewport frame target with debug readback enabled.
///
/// Temporarily removes `GpuDevice` and `TextureStore` from the world to satisfy
/// `FrameTargetDescriptor::create(&gpu, &mut textures)`, mirroring the
/// remove/reinsert pattern used by the render pipeline system.
fn create_frame_target(world: &mut World, width: u32, height: u32) -> FrameTarget {
    let descriptor = FrameTargetDescriptor::editor_viewport(width, height).with_debug_readback();

    let (gpu, textures) = (
        world.remove_resource::<GpuDevice>(),
        world.remove_resource::<TextureStore>(),
    );

    match (gpu, textures) {
        (Some(gpu), Some(mut textures)) => {
            let target = descriptor.create(&gpu, &mut textures);
            world.insert_resource(gpu);
            world.insert_resource(textures);
            target
        }
        (gpu, textures) => {
            // GPU unavailable: reinsert whatever we removed and return an
            // imported target with a placeholder handle. render() guards on
            // gpu_ready and never reads this texture in that case.
            if let Some(gpu) = gpu {
                world.insert_resource(gpu);
            }
            if let Some(textures) = textures {
                world.insert_resource(textures);
            }
            FrameTarget::imported(
                FrameTargetKind::EditorViewport,
                TextureHandle::PLACEHOLDER,
                width,
                height,
                TextureFormat::Rgba8UnormSrgb,
            )
        }
    }
}

/// World-space ray (origin, normalized direction) through viewport pixel
/// `(x, y)` for a camera at `eye` with the given `projection`. Screen y grows
/// downward, so it is flipped into +Y-up NDC. Direction is `Vec3::ZERO` only in
/// the degenerate case where unprojection collapses (caller treats it as a miss).
///
/// Split out from [`ViewportRenderer::camera_ray`] so the unproject sign
/// conventions can be unit-tested without building a GPU app.
fn camera_ray_through_pixel(
    eye: &GlobalTransform3D,
    projection: Mat4,
    width: f32,
    height: f32,
    x: f32,
    y: f32,
) -> (Vec3, Vec3) {
    let ndc_x = (x / width) * 2.0 - 1.0;
    let ndc_y = 1.0 - (y / height) * 2.0;
    let view = Mat4::look_at_rh(
        eye.position,
        eye.position + eye.rotation * Vec3::NEG_Z,
        eye.rotation * Vec3::Y,
    );
    let inv = (projection * view).inverse();
    let near_point = inv.project_point3(Vec3::new(ndc_x, ndc_y, 0.0));
    let far_point = inv.project_point3(Vec3::new(ndc_x, ndc_y, 1.0));
    (eye.position, (far_point - near_point).normalize_or_zero())
}

/// Intersect a world-space ray with an entity's local-space mesh AABB after
/// transforming it to world space. The 8 local corners are transformed and their
/// world min/max taken, giving a (loose under rotation) enclosing box — tight
/// enough for click picking. Returns the entry distance along the ray.
fn ray_aabb_world(
    origin: Vec3,
    dir: Vec3,
    local_min: [f32; 3],
    local_max: [f32; 3],
    transform: &GlobalTransform3D,
) -> Option<f32> {
    let lmin = Vec3::from(local_min);
    let lmax = Vec3::from(local_max);
    let mut wmin = Vec3::splat(f32::INFINITY);
    let mut wmax = Vec3::splat(f32::NEG_INFINITY);
    for i in 0..8u8 {
        let corner = Vec3::new(
            if i & 1 == 0 { lmin.x } else { lmax.x },
            if i & 2 == 0 { lmin.y } else { lmax.y },
            if i & 4 == 0 { lmin.z } else { lmax.z },
        );
        let world = transform.position + transform.rotation * (corner * transform.scale);
        wmin = wmin.min(world);
        wmax = wmax.max(world);
    }
    ray_aabb(origin, dir, wmin, wmax)
}

/// Slab-method ray vs axis-aligned box. Returns the nearest non-negative entry
/// distance, or `None` if the ray misses or the box lies entirely behind it.
fn ray_aabb(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    // 1/0 -> infinity is intentional: a zero-component direction never enters
    // that slab, and the min/max below collapse it to a clean miss/hit.
    let inv = Vec3::new(
        if dir.x != 0.0 {
            1.0 / dir.x
        } else {
            f32::INFINITY
        },
        if dir.y != 0.0 {
            1.0 / dir.y
        } else {
            f32::INFINITY
        },
        if dir.z != 0.0 {
            1.0 / dir.z
        } else {
            f32::INFINITY
        },
    );
    let t1 = (min - origin) * inv;
    let t2 = (max - origin) * inv;
    let tmin = t1.min(t2);
    let tmax = t1.max(t2);
    let entry = tmin.x.max(tmin.y).max(tmin.z);
    let exit = tmax.x.min(tmax.y).min(tmax.z);
    if exit < 0.0 || entry > exit {
        None
    } else {
        Some(entry.max(0.0))
    }
}

/// Draw-order key for 2D picking. Larger means drawn later (visually on top),
/// so picking the maximum key returns the topmost hit. Mirrors the sprite +
/// tilemap sort encoding (`acacia_sprite::sort_key`): `sort_layer` dominates,
/// then `order`; the entity id is a deterministic final tiebreak for hits that
/// share a layer and order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Pick2dKey {
    layer: u8,
    order: i16,
    entity: Entity,
}

impl Pick2dKey {
    fn new(layer: u8, order: i16, entity: Entity) -> Self {
        Self {
            layer,
            order,
            entity,
        }
    }
}

/// Test whether world-space point `world_pt` lands inside a sprite quad placed
/// by the render path's affine `M = T(position) · R(rotation) · S(scale ·
/// sprite_size_world)`, with the pivot subtracted in the unit-quad space
/// (`world = M · (corner - pivot)`, corners in `[0, 1]²`).
///
/// Inverts the affine to recover the sprite-local `[0, 1]²` coordinate of the
/// point and reports a hit when it falls in the unit square. Negative scale
/// (flips) is handled by the same inverse — the sign cancels in `det`.
/// Degenerate scale (`|det| < EPSILON`) is a miss.
fn sprite_world_hit(
    world_pt: Vec2,
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    sprite_size_world: Vec2,
    pivot: Vec2,
) -> bool {
    let cos_r = rotation.cos();
    let sin_r = rotation.sin();
    let sx = scale.x * sprite_size_world.x;
    let sy = scale.y * sprite_size_world.y;
    let det = sx * sy;
    if det.abs() < f32::EPSILON {
        return false;
    }
    let rel = world_pt - position;
    // Inverse of M's linear part applied to `rel`, plus the pivot, recovers the
    // unit-quad coordinate `q`. M = [[cos·sx, -sin·sy], [sin·sx, cos·sy]].
    let q_x = (cos_r * sy * rel.x + sin_r * sy * rel.y) / det + pivot.x;
    let q_y = (-sin_r * sx * rel.x + cos_r * sx * rel.y) / det + pivot.y;
    (0.0..=1.0).contains(&q_x) && (0.0..=1.0).contains(&q_y)
}

/// Test whether world-space point `world_pt` lands on an *occupied* tile of a
/// tilemap layer. Tilemaps honour only their transform position (rotation/scale
/// are out of scope per the 2D spec): tile `(0, 0)`'s min corner sits at
/// `origin`, and tile `(cx, cy)`'s min corner sits at
/// `origin + (cx, cy) · tile_world_size`, where
/// `tile_world_size = tile_size_px / pixels_per_unit` (rows run upward with
/// `+Y`, matching the render path's `visible_tile_range`).
///
/// For `Projection::Orthogonal` the test is cell-precise: the world point is
/// resolved to a grid cell and reports a hit only when that cell is in bounds
/// and occupied (`get_tile(..).is_some()`). This lets a higher-layer tilemap's
/// empty cells fall through to whatever sprite/tilemap renders beneath them.
/// An unhydrated map has all-`None` tiles and therefore never picks — the
/// intended degradation.
///
/// For `Projection::Isometric` the test falls back to the whole-layer AABB;
/// cell-precise iso hit-testing (inverse diamond mapping) is future work.
fn tilemap_world_hit(
    world_pt: Vec2,
    origin: Vec2,
    tilemap: &acacia_tilemap::Tilemap,
    tile_size_px: glam::UVec2,
    ppu: f32,
) -> bool {
    let size = tilemap.size;
    if size.x == 0 || size.y == 0 || tile_size_px.x == 0 || tile_size_px.y == 0 {
        return false;
    }
    let tw = tile_size_px.x as f32 / ppu;
    let th = tile_size_px.y as f32 / ppu;
    let local = world_pt - origin;

    match tilemap.projection {
        acacia_tilemap::Projection::Orthogonal => {
            // Points below or left of the origin never land on a cell.
            if local.x < 0.0 || local.y < 0.0 {
                return false;
            }
            // Floor in `i64` and bounds-check BEFORE any cast to `u32`: a
            // negative `f32` cast straight to `u32` wraps to a huge value.
            let cx = (local.x / tw).floor() as i64;
            let cy = (local.y / th).floor() as i64;
            if cx < 0 || cy < 0 || cx >= size.x as i64 || cy >= size.y as i64 {
                return false;
            }
            tilemap.get_tile(cx as u32, cy as u32).is_some()
        }
        // Iso cell-precise picking needs the inverse diamond mapping; until
        // then, hit anywhere inside the layer's axis-aligned world AABB.
        acacia_tilemap::Projection::Isometric => {
            let extent = Vec2::new(size.x as f32 * tw, size.y as f32 * th);
            let max = origin + extent;
            local.x >= 0.0 && world_pt.x <= max.x && local.y >= 0.0 && world_pt.y <= max.y
        }
    }
}

/// Build one mesh for a ground grid on the XZ plane: `2*lines+1` thin bars each
/// way across `[-half, half]`. Each bar is a transformed copy of the unit cube,
/// so winding, normals and UVs match the proven cube path (no cull surprises in
/// the unlit pipeline).
fn build_grid_mesh(half: f32, lines: i32, thickness: f32) -> Mesh {
    let unit = cube_mesh();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut tangents = Vec::new();
    let mut indices = Vec::new();
    let mut add_bar = |center: [f32; 3], scale: [f32; 3]| {
        let base = positions.len() as u32;
        for p in &unit.positions {
            positions.push([
                p[0] * scale[0] + center[0],
                p[1] * scale[1] + center[1],
                p[2] * scale[2] + center[2],
            ]);
        }
        normals.extend_from_slice(&unit.normals);
        uvs.extend_from_slice(&unit.uvs);
        tangents.extend_from_slice(&unit.tangents);
        for index in &unit.indices {
            indices.push(base + index);
        }
    };
    let span = half * 2.0;
    let lines = lines.max(1);
    for i in -lines..=lines {
        let c = (i as f32 / lines as f32) * half;
        add_bar([0.0, 0.0, c], [span, thickness, thickness]); // bar along X
        add_bar([c, 0.0, 0.0], [thickness, thickness, span]); // bar along Z
    }
    let uv_sets = vec![uvs.clone()];
    Mesh {
        positions,
        normals,
        uvs,
        uv_sets,
        colors: Vec::new(),
        tangents,
        indices,
        bounds: BoundingBox {
            min: [-half, -thickness, -half],
            max: [half, thickness, half],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

fn draw_editor_2d_grid(frame: &mut [u8], width: u32, height: u32, rect: acacia_sprite::Rect2) {
    if width == 0 || height == 0 || rect.width() <= f32::EPSILON || rect.height() <= f32::EPSILON {
        return;
    }
    let expected_len = width as usize * height as usize * 4;
    if frame.len() < expected_len {
        return;
    }

    let world_per_pixel = rect.height() / height as f32;
    let step = nice_grid_step(world_per_pixel * EDITOR_2D_GRID_TARGET_PX);
    if step <= f32::EPSILON {
        return;
    }

    let start_x = (rect.min.x / step).floor() as i32;
    let end_x = (rect.max.x / step).ceil() as i32;
    let start_y = (rect.min.y / step).floor() as i32;
    let end_y = (rect.max.y / step).ceil() as i32;
    if end_x - start_x > EDITOR_2D_GRID_MAX_LINES || end_y - start_y > EDITOR_2D_GRID_MAX_LINES {
        return;
    }

    for line in start_x..=end_x {
        let world_x = line as f32 * step;
        let x = ((world_x - rect.min.x) / rect.width() * width as f32).round() as i32;
        let color = if line == 0 {
            EDITOR_2D_GRID_AXIS_Y
        } else if line.rem_euclid(10) == 0 {
            EDITOR_2D_GRID_MAJOR
        } else {
            EDITOR_2D_GRID_MINOR
        };
        draw_vertical_line(frame, width, height, x, color);
    }

    for line in start_y..=end_y {
        let world_y = line as f32 * step;
        let y = ((rect.max.y - world_y) / rect.height() * height as f32).round() as i32;
        let color = if line == 0 {
            EDITOR_2D_GRID_AXIS_X
        } else if line.rem_euclid(10) == 0 {
            EDITOR_2D_GRID_MAJOR
        } else {
            EDITOR_2D_GRID_MINOR
        };
        draw_horizontal_line(frame, width, height, y, color);
    }
}

fn nice_grid_step(target: f32) -> f32 {
    if !target.is_finite() || target <= f32::EPSILON {
        return 1.0;
    }
    let exponent = target.log10().floor();
    let base = 10.0_f32.powf(exponent);
    let normalized = target / base;
    let multiplier = if normalized <= 1.0 {
        1.0
    } else if normalized <= 2.0 {
        2.0
    } else if normalized <= 5.0 {
        5.0
    } else {
        10.0
    };
    multiplier * base
}

fn draw_vertical_line(frame: &mut [u8], width: u32, height: u32, x: i32, color: [u8; 4]) {
    if x < 0 || x >= width as i32 {
        return;
    }
    let x = x as u32;
    for y in 0..height {
        blend_pixel(frame, width, x, y, color);
    }
}

fn draw_horizontal_line(frame: &mut [u8], width: u32, height: u32, y: i32, color: [u8; 4]) {
    if y < 0 || y >= height as i32 {
        return;
    }
    let y = y as u32;
    for x in 0..width {
        blend_pixel(frame, width, x, y, color);
    }
}

fn blend_pixel(frame: &mut [u8], width: u32, x: u32, y: u32, color: [u8; 4]) {
    let idx = ((y * width + x) * 4) as usize;
    if idx + 3 >= frame.len() {
        return;
    }
    let alpha = color[3] as f32 / 255.0;
    let inv_alpha = 1.0 - alpha;
    frame[idx] = (color[0] as f32 * alpha + frame[idx] as f32 * inv_alpha).round() as u8;
    frame[idx + 1] = (color[1] as f32 * alpha + frame[idx + 1] as f32 * inv_alpha).round() as u8;
    frame[idx + 2] = (color[2] as f32 * alpha + frame[idx + 2] as f32 * inv_alpha).round() as u8;
    frame[idx + 3] = frame[idx + 3].max(color[3]);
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
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_loader::Handle;
    use acacia_mesh::{cube_mesh, encode_mesh, sphere_mesh, Mesh};
    use acacia_node::{NodeData, NodeFile, NodeHeader};
    use uuid::Uuid;

    fn at(position: Vec3) -> GlobalTransform3D {
        GlobalTransform3D {
            position,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    #[test]
    fn debug_magenta_frame_detection_requires_nearly_full_frame() {
        let magenta = [255u8, 0, 255, 255].repeat(100);
        assert!(is_debug_magenta_frame(&magenta));

        let mut mixed = magenta;
        for px in mixed.chunks_exact_mut(4).take(4) {
            px.copy_from_slice(&[0, 0, 0, 255]);
        }
        assert!(!is_debug_magenta_frame(&mixed));
    }

    #[test]
    fn debug_magenta_contamination_rejects_partial_clear_leaks() {
        let mut pixels = [0u8, 0, 0, 255].repeat(100);
        for px in pixels.chunks_exact_mut(4).take(5) {
            px.copy_from_slice(&[255, 0, 255, 255]);
        }
        assert!(is_debug_magenta_contaminated(&pixels));

        let mut small = [0u8, 0, 0, 255].repeat(100);
        for px in small.chunks_exact_mut(4).take(4) {
            px.copy_from_slice(&[255, 0, 255, 255]);
        }
        assert!(!is_debug_magenta_contaminated(&small));
    }

    #[test]
    fn transparent_frame_detection_rejects_uninitialized_readbacks() {
        let transparent = [0u8, 0, 0, 0].repeat(100);
        assert!(is_transparent_frame(&transparent));

        let mut visible = transparent;
        visible[3] = 255;
        assert!(!is_transparent_frame(&visible));
    }

    #[test]
    fn contain_rgba_nearest_pillarboxes_wide_targets() {
        let source = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
        let resized = contain_rgba_nearest(&source, 2, 2, 4, 2).expect("valid source");
        assert_eq!(
            resized,
            vec![
                0, 0, 0, 255, 1, 2, 3, 255, 4, 5, 6, 255, 0, 0, 0, 255, 0, 0, 0, 255, 7, 8, 9, 255,
                10, 11, 12, 255, 0, 0, 0, 255,
            ]
        );
    }

    #[test]
    fn contain_rgba_nearest_letterboxes_tall_targets() {
        let source = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
        let resized = contain_rgba_nearest(&source, 2, 2, 2, 4).expect("valid source");
        assert_eq!(
            resized,
            vec![
                0, 0, 0, 255, 0, 0, 0, 255, 1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12,
                255, 0, 0, 0, 255, 0, 0, 0, 255,
            ]
        );
    }

    #[test]
    fn runtime_camera_status_reports_active_camera2d_transform_and_output() {
        let mut r = ViewportRenderer::new(1280, 720);
        let entity = r.app.world.spawn();
        r.app.world.add_component(
            entity,
            acacia_sprite::Camera2D {
                zoom: 2.0,
                priority: 7,
                ..Default::default()
            },
        );
        r.app.world.add_component(
            entity,
            GlobalTransform2D {
                position: Vec2::new(12.5, -3.25),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );

        let status = r.runtime_camera_status();

        assert!(status.contains("Camera2D"));
        assert!(status.contains("pos (12.50, -3.25)"));
        assert!(status.contains("priority 7"));
        assert!(status.contains("zoom 2.00"));
        assert!(status.contains("output 1280x720 (1.78:1)"));
    }

    #[test]
    fn editor_camera2d_preserves_world_height_across_resize() {
        let mut r = ViewportRenderer::new(1280, 720);
        let entity = r.app.world.spawn();
        r.app.world.add_component(
            entity,
            acacia_sprite::Camera2D {
                zoom: 2.0,
                priority: 7,
                ..Default::default()
            },
        );
        r.app.world.add_component(
            entity,
            GlobalTransform2D {
                position: Vec2::new(2.0, 3.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );

        r.configure_editor_camera_2d();
        let first = *r
            .app
            .world
            .get_component::<acacia_sprite::Camera2D>(r.editor_camera_2d)
            .expect("editor camera should exist");
        let first_transform = *r
            .app
            .world
            .get_component::<GlobalTransform2D>(r.editor_camera_2d)
            .expect("editor camera transform should exist");

        r.resize(1280, 1440);
        r.configure_editor_camera_2d();
        let resized = *r
            .app
            .world
            .get_component::<acacia_sprite::Camera2D>(r.editor_camera_2d)
            .expect("editor camera should exist after resize");
        let resized_transform = *r
            .app
            .world
            .get_component::<GlobalTransform2D>(r.editor_camera_2d)
            .expect("editor camera transform should exist after resize");

        assert_eq!(first_transform.position, Vec2::new(2.0, 3.0));
        assert_eq!(resized_transform.position, first_transform.position);
        assert!(first.enabled);
        assert!(resized.enabled);
        assert!((first.zoom - 2.0).abs() < 1.0e-4);
        assert!((resized.zoom - 4.0).abs() < 1.0e-4);

        let status = r.runtime_camera_status();
        assert!(status.contains("Camera2D"));
        assert!(status.contains("priority 7"));
        assert!(status.contains("zoom 2.00"));
    }

    #[test]
    fn editor_2d_pan_and_zoom_drive_the_editor_camera() {
        let mut r = ViewportRenderer::new(1280, 720);
        let entity = r.app.world.spawn();
        r.app.world.add_component(
            entity,
            acacia_sprite::Camera2D {
                zoom: 2.0,
                priority: 7,
                ..Default::default()
            },
        );
        r.app
            .world
            .add_component(entity, GlobalTransform2D::identity());

        r.configure_editor_camera_2d();
        r.pan_view(100.0, 50.0);
        r.configure_editor_camera_2d();
        let transform = *r
            .app
            .world
            .get_component::<GlobalTransform2D>(r.editor_camera_2d)
            .expect("editor camera transform should exist");
        assert!(transform.position.x < 0.0);
        assert!(transform.position.y > 0.0);

        let before = r.editor_camera_2d_world_height.expect("seeded height");
        r.zoom_view(120.0);
        let after = r.editor_camera_2d_world_height.expect("zoomed height");
        assert!(after < before, "positive wheel delta should zoom in");
    }

    #[test]
    fn editor_2d_grid_draws_world_axes() {
        let width = 5;
        let height = 5;
        let mut frame = vec![0_u8; width * height * 4];
        for pixel in frame.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
        draw_editor_2d_grid(
            &mut frame,
            width as u32,
            height as u32,
            acacia_sprite::Rect2::new(Vec2::splat(-2.0), Vec2::splat(2.0)),
        );

        let axis_intersection = ((3 * width + 3) * 4) as usize;
        assert!(
            frame[axis_intersection] > 0
                || frame[axis_intersection + 1] > 0
                || frame[axis_intersection + 2] > 0
        );
    }

    #[test]
    fn ray_aabb_hits_box_ahead_and_misses_to_the_side() {
        // From +Z aimed down -Z, a unit box at the origin is entered at t ~= 4.
        let hit = ray_aabb(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::NEG_Z,
            Vec3::splat(-1.0),
            Vec3::splat(1.0),
        );
        assert!((hit.expect("ray should hit") - 4.0).abs() < 1e-4);

        // Same origin aimed along +X never enters the box.
        assert!(ray_aabb(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::X,
            Vec3::splat(-1.0),
            Vec3::splat(1.0),
        )
        .is_none());
    }

    #[test]
    fn ray_aabb_world_tracks_the_entity_transform() {
        let (min, max) = ([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]);
        let origin = Vec3::new(0.0, 0.0, 5.0);
        let dir = Vec3::NEG_Z;
        assert!(ray_aabb_world(origin, dir, min, max, &at(Vec3::ZERO)).is_some());
        // Translated far aside, the same ray misses it.
        assert!(ray_aabb_world(origin, dir, min, max, &at(Vec3::new(100.0, 0.0, 0.0))).is_none());
    }

    #[test]
    fn camera_ray_center_aims_along_the_view_and_hits_a_centered_cube() {
        // Camera at (0,0,5) with identity rotation looks straight down -Z.
        let eye = at(Vec3::new(0.0, 0.0, 5.0));
        let projection = Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 1000.0);
        let (origin, dir) = camera_ray_through_pixel(&eye, projection, 256.0, 256.0, 128.0, 128.0);
        assert!((origin - eye.position).length() < 1e-5);
        assert!(
            dir.z < -0.99,
            "center ray should point along -Z, got {dir:?}"
        );
        assert!(ray_aabb_world(origin, dir, [-0.5; 3], [0.5; 3], &at(Vec3::ZERO)).is_some());
    }

    #[test]
    fn camera_ray_top_pixel_tilts_upward() {
        let eye = at(Vec3::new(0.0, 0.0, 5.0));
        let projection = Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 1000.0);
        let (_, dir) = camera_ray_through_pixel(&eye, projection, 256.0, 256.0, 128.0, 10.0);
        assert!(
            dir.y > 0.0,
            "top-of-screen ray should tilt upward, got {dir:?}"
        );
    }

    #[test]
    fn pick_node_at_selects_the_cube_the_camera_frames() {
        // The default editor camera frames the origin, so a cube there is under
        // the center pixel. This exercises camera_ray + bounds test + id mapping.
        let mut renderer = ViewportRenderer::new(256, 256);
        let entity = renderer.app.world.spawn();
        renderer.app.world.add_component(entity, at(Vec3::ZERO));
        let handle = Handle::<Mesh>::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(cube_mesh());
        renderer.app.world.add_component(
            entity,
            MeshFilter {
                mesh: handle,
                lod_meshes: Vec::new(),
            },
        );
        renderer
            .entity_to_node
            .insert(entity, "cube-node".to_string());

        assert_eq!(
            renderer.pick_node_at(128.0, 128.0).as_deref(),
            Some("cube-node")
        );
    }

    #[test]
    fn frame_selected_targets_the_selected_node_transform() {
        let mut renderer = ViewportRenderer::new(256, 256);
        scene_node_at(&mut renderer, "selected-node", Vec3::new(3.0, 4.0, -2.0));
        renderer.set_selection(Some("selected-node".to_string()));

        assert!(renderer.frame_selected());
        assert!((renderer.camera().target() - Vec3::new(3.0, 4.0, -2.0)).length() < 1e-4);
    }

    #[test]
    fn frame_selected_uses_2d_transform_when_no_3d_transform_exists() {
        let mut renderer = ViewportRenderer::new(256, 256);
        let entity = renderer.app.world.spawn();
        renderer.app.world.add_component(
            entity,
            GlobalTransform2D {
                position: Vec2::new(12.0, -8.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );
        renderer
            .entity_to_node
            .insert(entity, "selected-2d-node".to_string());
        renderer.set_selection(Some("selected-2d-node".to_string()));

        assert!(renderer.frame_selected());
        assert!((renderer.camera().target() - Vec3::new(12.0, -8.0, 0.0)).length() < 1e-4);
    }

    #[test]
    fn set_world_loads_real_meshes_from_the_import_cache() {
        // End-to-end: a world node referencing a mesh asset whose ACM bytes sit in
        // the import cache must hydrate the real geometry.
        let dir = tempfile::tempdir().unwrap();
        let mesh_id = AssetId::new();
        let sphere = sphere_mesh(32, 16);
        let expected = sphere.positions.len();
        std::fs::write(
            dir.path().join(format!("{mesh_id}.bin")),
            encode_mesh(&sphere),
        )
        .unwrap();

        // Author one node with a MeshFilter3D pointing at that asset.
        let mut mesh_fields = toml::Table::new();
        mesh_fields.insert("Mesh".to_string(), toml::Value::String(mesh_id.to_string()));
        let mut components = toml::Table::new();
        components.insert("MeshFilter3D".to_string(), toml::Value::Table(mesh_fields));
        let scene = NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "World".to_string(),
                format_version: 1,
                settings: Default::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: "Cube".to_string(),
                order: 0,
                parent: None,
                dimension: None,
                transform_3d: Some(Default::default()),
                transform_2d: None,
                components,
                scripts: toml::Table::new(),
                instance: None,
                overrides: None,
            }],
        };

        let mut renderer = ViewportRenderer::new(64, 64);
        renderer.set_mesh_cache_dir(dir.path().to_path_buf());
        renderer.set_world(&scene).unwrap();

        let loaded: Vec<usize> = renderer
            .app
            .world
            .iter_all_instances::<MeshFilter>()
            .iter()
            .filter_map(|(_, filter)| filter.mesh.get().map(|mesh| mesh.positions.len()))
            .collect();
        assert!(
            loaded.contains(&expected),
            "expected the real {expected}-vertex sphere to load, got {loaded:?}"
        );
    }

    /// A scaffold-style untextured unlit material, the shape `default.acaciadata`
    /// carries.
    const DEFAULT_UNLIT_ACACIADATA: &str = "type = \"acacia.material.unlit\"\n\n\
         base_color = [1.0, 1.0, 1.0, 1.0]\n\
         alpha_mode = \"opaque\"\n";

    /// Author a one-node scene whose `MeshRenderer3D` references `material_id`.
    fn scene_with_material_renderer(material_id: AssetId) -> NodeFile {
        let mut renderer_fields = toml::Table::new();
        renderer_fields.insert(
            "Material".to_string(),
            toml::Value::String(material_id.to_string()),
        );
        let mut components = toml::Table::new();
        components.insert(
            "MeshRenderer3D".to_string(),
            toml::Value::Table(renderer_fields),
        );
        NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "World".to_string(),
                format_version: 1,
                settings: Default::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: "Cube".to_string(),
                order: 0,
                parent: None,
                dimension: None,
                transform_3d: Some(Default::default()),
                transform_2d: None,
                components,
                scripts: toml::Table::new(),
                instance: None,
                overrides: None,
            }],
        }
    }

    #[test]
    fn set_world_hydrates_materials_from_the_import_cache() {
        // A material whose `.acaciadata` bytes sit in the import cache must reach
        // the `MaterialStore` without any built runtime catalog.
        let dir = tempfile::tempdir().unwrap();
        let material_id = AssetId::new();
        std::fs::write(
            dir.path().join(format!("{material_id}.bin")),
            DEFAULT_UNLIT_ACACIADATA,
        )
        .unwrap();

        let scene = scene_with_material_renderer(material_id);

        let mut renderer = ViewportRenderer::new(64, 64);
        renderer.set_mesh_cache_dir(dir.path().to_path_buf());
        renderer.set_world(&scene).unwrap();

        let store = renderer
            .app
            .world
            .get_resource::<MaterialStore>()
            .expect("editor viewport registers a MaterialStore");
        assert!(
            store.contains(MaterialId(material_id)),
            "material should hydrate from the import cache"
        );
        let material = store
            .get::<UnlitMaterial>(MaterialId(material_id))
            .expect("default.acaciadata routes to the unlit draw list");
        assert_eq!(material.base_color, [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn set_world_hydrates_materials_from_the_registry_when_absent_from_cache() {
        // With the material missing from the import cache, the project's
        // `assets.registry` source path must still resolve the bytes.
        let project = tempfile::tempdir().unwrap();
        let cache = project.path().join(".acacia-cache/imports/desktop");
        std::fs::create_dir_all(&cache).unwrap();

        let material_id = AssetId::new();
        let material_rel = "assets/materials/default.acaciadata";
        let material_abs = project.path().join(material_rel);
        std::fs::create_dir_all(material_abs.parent().unwrap()).unwrap();
        std::fs::write(&material_abs, DEFAULT_UNLIT_ACACIADATA).unwrap();

        let registry = format!("[[assets]]\nid = \"{material_id}\"\npath = \"{material_rel}\"\n");
        std::fs::write(project.path().join("assets.registry"), registry).unwrap();

        // The cache directory is empty, so resolution must fall through to the
        // registry source path.
        let scene = scene_with_material_renderer(material_id);

        let mut renderer = ViewportRenderer::new(64, 64);
        renderer.set_mesh_cache_dir(cache);
        renderer.set_project_root(project.path().to_path_buf());
        renderer.set_world(&scene).unwrap();

        let store = renderer
            .app
            .world
            .get_resource::<MaterialStore>()
            .expect("editor viewport registers a MaterialStore");
        assert!(
            store.contains(MaterialId(material_id)),
            "material should hydrate from the registry source path"
        );
        assert!(store
            .get::<UnlitMaterial>(MaterialId(material_id))
            .is_some());
    }

    /// Register a selectable world node at `pos` with the given node id.
    fn scene_node_at(renderer: &mut ViewportRenderer, id: &str, pos: Vec3) -> Entity {
        let entity = renderer.app.world.spawn();
        renderer.app.world.add_component(entity, at(pos));
        renderer.entity_to_node.insert(entity, id.to_string());
        entity
    }

    fn identity_transform() -> TransformValues {
        TransformValues {
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        }
    }

    #[test]
    fn gizmo_hidden_until_selection_then_follows_the_node() {
        let mut r = ViewportRenderer::new(256, 256);
        r.update_gizmo();
        for &e in &r.gizmo_axes {
            assert!(
                !r.app
                    .world
                    .get_component::<MeshRenderer>(e)
                    .unwrap()
                    .enabled
            );
        }

        scene_node_at(&mut r, "n", Vec3::new(2.0, 0.0, 0.0));
        r.set_selection(Some("n".to_string()));
        r.update_gizmo();
        for &e in &r.gizmo_axes {
            assert!(
                r.app
                    .world
                    .get_component::<MeshRenderer>(e)
                    .unwrap()
                    .enabled
            );
        }
        // The X handle extends out along +X from the node it follows.
        let x_pos = r
            .app
            .world
            .get_component::<GlobalTransform3D>(r.gizmo_axes[0])
            .unwrap()
            .position;
        assert!(
            x_pos.x > 2.0,
            "X handle should sit past the node, got {x_pos:?}"
        );
    }

    #[test]
    fn select_tool_hides_the_gizmo_and_refuses_grabs() {
        let mut r = ViewportRenderer::new(256, 256);
        scene_node_at(&mut r, "n", Vec3::new(2.0, 0.0, 0.0));
        r.set_selection(Some("n".to_string()));

        // Move tool (default): gizmo shows and the X handle is grabbable.
        r.update_gizmo();
        assert!(r.gizmo_visible);
        for &e in &r.gizmo_axes {
            assert!(
                r.app
                    .world
                    .get_component::<MeshRenderer>(e)
                    .unwrap()
                    .enabled
            );
        }

        // Select tool: gizmo hides even with a live selection, and a grab where
        // the X handle was now misses (so the click falls through to picking).
        r.set_gizmo_visible(false);
        r.update_gizmo();
        assert!(!r.gizmo_visible);
        for &e in &r.gizmo_axes {
            assert!(
                !r.app
                    .world
                    .get_component::<MeshRenderer>(e)
                    .unwrap()
                    .enabled
            );
        }
        assert!(
            !r.try_begin_gizmo_drag(128.0, 128.0, identity_transform()),
            "Select tool must not start a gizmo drag"
        );
    }

    #[test]
    fn gizmo_move_drag_is_identity_at_start_and_axis_constrained() {
        let mut r = ViewportRenderer::new(256, 256);
        scene_node_at(&mut r, "n", Vec3::ZERO);
        r.set_selection(Some("n".to_string()));
        r.set_gizmo_tool(GizmoTool::Move);

        assert!(r.begin_gizmo_drag(GizmoAxis::X, 128.0, 128.0, identity_transform()));
        // Dragging back to the start pixel reproduces the start transform.
        let same = r.gizmo_drag_to(128.0, 128.0).unwrap();
        assert!(same.position[0].abs() < 1e-3);
        // Translation is constrained to the grabbed axis: Y and Z never move.
        let moved = r.gizmo_drag_to(180.0, 110.0).unwrap();
        assert_eq!(moved.position[1], 0.0);
        assert_eq!(moved.position[2], 0.0);
    }

    #[test]
    fn gizmo_scale_and_rotate_are_identity_at_start() {
        let mut r = ViewportRenderer::new(256, 256);
        scene_node_at(&mut r, "n", Vec3::ZERO);
        r.set_selection(Some("n".to_string()));

        r.set_gizmo_tool(GizmoTool::Scale);
        assert!(r.begin_gizmo_drag(GizmoAxis::Y, 128.0, 128.0, identity_transform()));
        let scaled = r.gizmo_drag_to(128.0, 128.0).unwrap();
        assert!((scaled.scale[1] - 1.0).abs() < 1e-3);
        r.end_gizmo_drag();

        r.set_gizmo_tool(GizmoTool::Rotate);
        assert!(r.begin_gizmo_drag(GizmoAxis::Z, 128.0, 128.0, identity_transform()));
        let rotated = r.gizmo_drag_to(128.0, 128.0).unwrap();
        assert!((rotated.rotation[3].abs() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn gizmo_axis_is_none_without_a_selection() {
        let r = ViewportRenderer::new(256, 256);
        assert_eq!(r.gizmo_axis_at(128.0, 128.0), GizmoAxis::None);
    }

    #[test]
    fn ground_grid_is_built_and_always_visible() {
        // 10 lines each side -> 21 bars per axis -> 42 unit-cube bars total.
        let grid = build_grid_mesh(10.0, 10, 0.012);
        let unit = cube_mesh();
        assert_eq!(grid.positions.len(), 42 * unit.positions.len());
        assert_eq!(grid.indices.len(), 42 * unit.indices.len());
        assert_eq!(grid.bounds.min, [-10.0, -0.012, -10.0]);
        assert_eq!(grid.bounds.max, [10.0, 0.012, 10.0]);

        let r = ViewportRenderer::new(64, 64);
        let carries_grid = r
            .app
            .world
            .get_component::<MeshFilter>(r.grid_entity)
            .and_then(|filter| filter.mesh.get())
            .is_some_and(|mesh| mesh.positions.len() == grid.positions.len());
        assert!(carries_grid, "grid entity should carry the grid mesh");
        assert!(
            r.app
                .world
                .get_component::<MeshRenderer>(r.grid_entity)
                .unwrap()
                .enabled,
            "grid is always visible"
        );
    }

    #[test]
    fn grid_is_not_pickable() {
        // With only the grid present (no selectable nodes), a center click hits
        // nothing — the grid overlay is excluded from picking.
        let r = ViewportRenderer::new(256, 256);
        assert_eq!(r.pick_node_at(128.0, 128.0), None);
    }

    // --- 2D sprite/tilemap picking -----------------------------------------

    /// Loaded `TextureAtlas` handle. Picking never touches the atlas, but
    /// sprites need their `atlas` field resolvable for the render-parity skip
    /// check to pass, and tilesets carry one too.
    fn loaded_atlas_2d() -> Handle<acacia_sprite::TextureAtlas> {
        let atlas = acacia_sprite::TextureAtlas {
            width: 256,
            height: 256,
            ..Default::default()
        };
        let h = Handle::<acacia_sprite::TextureAtlas>::new(AssetId::new());
        h.set_loading();
        h.set_loaded(atlas);
        h
    }

    /// Loaded sprite handle: a `size_px` × `size_px` rect at the given `ppu`
    /// and `pivot`. Built directly (no importer / import cache), the same way
    /// `acacia-sprite`'s render tests do.
    fn loaded_sprite_2d(size_px: f32, ppu: f32, pivot: Vec2) -> Handle<acacia_sprite::Sprite> {
        let sprite = acacia_sprite::Sprite::from_atlas(
            loaded_atlas_2d(),
            acacia_sprite::Rect2::new(Vec2::ZERO, Vec2::splat(size_px)),
            pivot,
            ppu,
        );
        let h = Handle::<acacia_sprite::Sprite>::new(AssetId::new());
        h.set_loading();
        h.set_loaded(sprite);
        h
    }

    /// Unloaded sprite handle: never resolves, so picking must skip it.
    fn unloaded_sprite_2d() -> Handle<acacia_sprite::Sprite> {
        Handle::<acacia_sprite::Sprite>::new(AssetId::new())
    }

    /// Spawn a sprite node and register it for picking. Returns the node id.
    fn spawn_sprite_node(
        r: &mut ViewportRenderer,
        id: &str,
        position: Vec2,
        renderer: acacia_sprite::SpriteRenderer2D,
    ) -> Entity {
        let entity = r.app.world.spawn();
        r.app.world.add_component(
            entity,
            GlobalTransform2D {
                position,
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );
        r.app.world.add_component(entity, renderer);
        r.entity_to_node.insert(entity, id.to_string());
        entity
    }

    /// Loaded tileset handle with the given pixel tile size. Tile defs are
    /// irrelevant to whole-layer picking, so the list is empty.
    fn loaded_tileset_2d(tile_size: glam::UVec2) -> Handle<acacia_tilemap::Tileset> {
        let tileset = acacia_tilemap::Tileset {
            atlas: loaded_atlas_2d(),
            tile_size,
            tiles: Vec::new(),
        };
        let h = Handle::<acacia_tilemap::Tileset>::new(AssetId::new());
        h.set_loading();
        h.set_loaded(tileset);
        h
    }

    #[test]
    fn pick_2d_sprite_center_returns_node() {
        // 64px sprite, ppu 100 -> 0.64 world units, camera at origin. The center
        // pixel maps to world origin, which sits inside the centered sprite.
        let mut r = ViewportRenderer::new(256, 256);
        let renderer =
            acacia_sprite::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
        spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
        r.configure_editor_camera_2d();

        assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("sprite"));
    }

    #[test]
    fn pick_2d_sprite_misses_outside_bounds() {
        let mut r = ViewportRenderer::new(256, 256);
        let renderer =
            acacia_sprite::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
        spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, renderer);
        r.configure_editor_camera_2d();

        // Top-left corner pixel is far outside the small centered sprite.
        assert_eq!(r.pick_node_at(2.0, 2.0), None);
    }

    #[test]
    fn pick_2d_rotated_sprite_hits_inside_obb_and_misses_axis_aligned_corner() {
        // A tall sprite (16x128 px) rotated 90 deg becomes wide. A point that
        // would be inside the unrotated box (above center, along local +Y) ends
        // up outside the rotated OBB, and a point along the new wide axis lands
        // inside it.
        let mut r = ViewportRenderer::new(256, 256);
        let sprite = {
            // 16 wide x 128 tall, ppu 100 -> 0.16 x 1.28 world units.
            let h = Handle::<acacia_sprite::Sprite>::new(AssetId::new());
            let s = acacia_sprite::Sprite::from_atlas(
                loaded_atlas_2d(),
                acacia_sprite::Rect2::new(Vec2::ZERO, Vec2::new(16.0, 128.0)),
                Vec2::splat(0.5),
                100.0,
            );
            h.set_loading();
            h.set_loaded(s);
            h
        };
        let entity = r.app.world.spawn();
        r.app.world.add_component(
            entity,
            GlobalTransform2D {
                position: Vec2::ZERO,
                rotation: std::f32::consts::FRAC_PI_2,
                scale: Vec2::ONE,
            },
        );
        r.app
            .world
            .add_component(entity, acacia_sprite::SpriteRenderer2D::new(sprite));
        r.entity_to_node.insert(entity, "tall".to_string());
        r.configure_editor_camera_2d();

        // World point 0.5 units along +X: inside the rotated (now-wide) box, but
        // outside the unrotated 0.16-wide box.
        let on_x = world_to_pixel(&r, Vec2::new(0.5, 0.0));
        assert_eq!(
            r.pick_node_at(on_x.x, on_x.y).as_deref(),
            Some("tall"),
            "point along the rotated long axis must hit"
        );
        // World point 0.5 units along +Y: inside the unrotated tall box, but the
        // 90-deg rotation makes the box only 0.16 tall there -> miss.
        let on_y = world_to_pixel(&r, Vec2::new(0.0, 0.5));
        assert_eq!(
            r.pick_node_at(on_y.x, on_y.y),
            None,
            "point along the original long axis must miss after rotation"
        );
    }

    #[test]
    fn pick_2d_overlapping_sprites_topmost_layer_wins() {
        let mut r = ViewportRenderer::new(256, 256);
        let lower =
            acacia_sprite::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
                .with_sort_layer(0)
                .with_order(50);
        let upper =
            acacia_sprite::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
                .with_sort_layer(1)
                .with_order(0);
        spawn_sprite_node(&mut r, "lower", Vec2::ZERO, lower);
        spawn_sprite_node(&mut r, "upper", Vec2::ZERO, upper);
        r.configure_editor_camera_2d();

        // Higher sort_layer wins even though the lower has a higher order.
        assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("upper"));
    }

    #[test]
    fn pick_2d_overlapping_sprites_topmost_order_wins_within_layer() {
        let mut r = ViewportRenderer::new(256, 256);
        let back =
            acacia_sprite::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
                .with_sort_layer(3)
                .with_order(1);
        let front =
            acacia_sprite::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
                .with_sort_layer(3)
                .with_order(2);
        spawn_sprite_node(&mut r, "back", Vec2::ZERO, back);
        spawn_sprite_node(&mut r, "front", Vec2::ZERO, front);
        r.configure_editor_camera_2d();

        assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("front"));
    }

    #[test]
    fn pick_2d_skips_invisible_sprite() {
        let mut r = ViewportRenderer::new(256, 256);
        let hidden =
            acacia_sprite::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
                .with_visible(false);
        spawn_sprite_node(&mut r, "hidden", Vec2::ZERO, hidden);
        r.configure_editor_camera_2d();

        assert_eq!(r.pick_node_at(128.0, 128.0), None);
    }

    #[test]
    fn pick_2d_skips_unloaded_sprite() {
        let mut r = ViewportRenderer::new(256, 256);
        // Has a SpriteRenderer2D (so 2D mode triggers) but the sprite asset
        // never loads -> nothing visible, nothing to pick.
        let renderer = acacia_sprite::SpriteRenderer2D::new(unloaded_sprite_2d());
        spawn_sprite_node(&mut r, "ghost", Vec2::ZERO, renderer);
        assert!(
            r.has_2d_editor_surface(),
            "an unloaded sprite still flips 2D mode on"
        );
        r.configure_editor_camera_2d();

        assert_eq!(r.pick_node_at(128.0, 128.0), None);
    }

    #[test]
    fn pick_2d_pivot_override_shifts_hit_region() {
        // A sprite pivoted at its bottom-left corner extends up-and-right from
        // its position, so the point one quarter-width up-and-right is inside,
        // while the same point relative to a centered pivot would be near the
        // edge. We assert the corner-pivot sprite is hit at a world point that
        // the asset (centered) pivot would miss.
        let mut r = ViewportRenderer::new(256, 256);

        // ppu 100, 64px -> 0.64 world units. Asset pivot is centered (0.5,0.5).
        let centered =
            acacia_sprite::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
        let centered_entity = spawn_sprite_node(&mut r, "centered", Vec2::ZERO, centered);
        r.configure_editor_camera_2d();

        // World point at (0.6, 0.6): outside the centered sprite (half-extent
        // 0.32) -> miss.
        let p = world_to_pixel(&r, Vec2::new(0.6, 0.6));
        assert_eq!(
            r.pick_node_at(p.x, p.y),
            None,
            "(0.6, 0.6) lies outside the centered sprite"
        );

        // Override the pivot to the bottom-left corner (0,0). Now the sprite's
        // body spans [0, 0.64] in both axes from its position, so (0.6, 0.6) is
        // inside it.
        if let Some(rend) = r
            .app
            .world
            .get_component_mut::<acacia_sprite::SpriteRenderer2D>(centered_entity)
        {
            *rend = rend
                .clone()
                .with_pivot(acacia_sprite::PivotMode::Override(Vec2::ZERO));
        }
        assert_eq!(
            r.pick_node_at(p.x, p.y).as_deref(),
            Some("centered"),
            "corner pivot extends the body up-and-right to cover (0.6, 0.6)"
        );
    }

    /// Spawn a position-only tilemap node and return its entity. The tilemap
    /// starts all-empty (`Tilemap::empty`); seed occupied cells with
    /// [`Tilemap::set_tile`] via `world.get_component_mut` as the test needs.
    fn spawn_tilemap_node(
        r: &mut ViewportRenderer,
        id: &str,
        origin: Vec2,
        size: glam::UVec2,
        tile_px: u32,
        sort_layer: u8,
        sort_order: i16,
        projection: acacia_tilemap::Projection,
    ) -> Entity {
        let entity = r.app.world.spawn();
        r.app.world.add_component(
            entity,
            GlobalTransform2D {
                position: origin,
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );
        let tilemap = acacia_tilemap::Tilemap::empty(
            loaded_tileset_2d(glam::UVec2::splat(tile_px)),
            Handle::<acacia_tilemap::TileData>::new(AssetId::new()),
            size,
            sort_layer,
            sort_order,
        )
        .with_projection(projection);
        r.app.world.add_component(entity, tilemap);
        r.entity_to_node.insert(entity, id.to_string());
        entity
    }

    /// Mark tile `(x, y)` occupied (tile id `0`) on the tilemap component of
    /// `entity`.
    fn occupy_tile(r: &mut ViewportRenderer, entity: Entity, x: u32, y: u32) {
        let tilemap = r
            .app
            .world
            .get_component_mut::<acacia_tilemap::Tilemap>(entity)
            .expect("entity has a Tilemap component");
        tilemap
            .set_tile(x, y, Some(0))
            .expect("tile coordinate in bounds");
    }

    #[test]
    fn pick_2d_tilemap_occupied_cell_returns_node() {
        // 4x4 grid of 16px tiles, ppu 100 -> 0.16 world units per tile -> the
        // map spans [0, 0.64] in both axes from its origin at (-0.32, -0.32),
        // i.e. centered on the origin. The centre pixel maps to world (0, 0),
        // which is cell (2, 2) in local space [0.32, 0.32].
        let mut r = ViewportRenderer::new(256, 256);
        let entity = spawn_tilemap_node(
            &mut r,
            "map",
            Vec2::splat(-0.32),
            glam::UVec2::splat(4),
            16,
            0,
            0,
            acacia_tilemap::Projection::Orthogonal,
        );
        occupy_tile(&mut r, entity, 2, 2);
        r.configure_editor_camera_2d();

        // Centre pixel -> world origin -> occupied cell (2, 2) -> hit.
        assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("map"));
        // A pixel mapping far outside the small map -> miss.
        let outside = world_to_pixel(&r, Vec2::new(2.0, 2.0));
        assert_eq!(r.pick_node_at(outside.x, outside.y), None);
    }

    #[test]
    fn pick_2d_tilemap_empty_cell_inside_aabb_misses() {
        // Occupied cell (0, 0) only. The centre pixel maps to cell (2, 2),
        // which is empty though well inside the layer AABB -> miss.
        let mut r = ViewportRenderer::new(256, 256);
        let entity = spawn_tilemap_node(
            &mut r,
            "map",
            Vec2::splat(-0.32),
            glam::UVec2::splat(4),
            16,
            0,
            0,
            acacia_tilemap::Projection::Orthogonal,
        );
        occupy_tile(&mut r, entity, 0, 0);
        r.configure_editor_camera_2d();

        // Centre pixel (cell 2,2) is empty -> miss, even though it is inside
        // the AABB that the old whole-layer test would have hit.
        assert_eq!(r.pick_node_at(128.0, 128.0), None);
        // The occupied corner cell (0, 0) spans world [-0.32, -0.16] -> centre
        // (-0.24, -0.24) -> hit.
        let on_cell = world_to_pixel(&r, Vec2::splat(-0.24));
        assert_eq!(r.pick_node_at(on_cell.x, on_cell.y).as_deref(), Some("map"));
    }

    #[test]
    fn pick_2d_tilemap_far_edge_cells_hit() {
        // Occupy the last row/column cell (3, 3): its world AABB is
        // [0.16, 0.32] in both axes. Its centre (0.24, 0.24) must hit, while
        // a point just past the map's far edge (0.33, 0.33) must miss.
        let mut r = ViewportRenderer::new(256, 256);
        let entity = spawn_tilemap_node(
            &mut r,
            "map",
            Vec2::splat(-0.32),
            glam::UVec2::splat(4),
            16,
            0,
            0,
            acacia_tilemap::Projection::Orthogonal,
        );
        occupy_tile(&mut r, entity, 3, 3);
        r.configure_editor_camera_2d();

        let on_cell = world_to_pixel(&r, Vec2::splat(0.24));
        assert_eq!(
            r.pick_node_at(on_cell.x, on_cell.y).as_deref(),
            Some("map"),
            "far-corner cell (3,3) is occupied -> hit"
        );
        // Just past the far edge of the map (extent ends at +0.32 world).
        let past_edge = world_to_pixel(&r, Vec2::splat(0.4));
        assert_eq!(r.pick_node_at(past_edge.x, past_edge.y), None);
    }

    #[test]
    fn pick_2d_tilemap_below_left_of_origin_misses() {
        // Exercise the negative-local guard: a point left/below the origin
        // must never wrap into a valid cell. Occupy everything so only the
        // guard (not emptiness) can produce the miss.
        let mut r = ViewportRenderer::new(256, 256);
        let entity = spawn_tilemap_node(
            &mut r,
            "map",
            Vec2::ZERO,
            glam::UVec2::splat(4),
            16,
            0,
            0,
            acacia_tilemap::Projection::Orthogonal,
        );
        for y in 0..4 {
            for x in 0..4 {
                occupy_tile(&mut r, entity, x, y);
            }
        }
        r.configure_editor_camera_2d();

        // Origin is (0, 0); cell (0, 0) spans world [0, 0.16]. A point at
        // (-0.05, -0.05) is below-left of the origin -> miss (guard), not a
        // wrapped-u32 cell.
        let below_left = world_to_pixel(&r, Vec2::splat(-0.05));
        assert_eq!(r.pick_node_at(below_left.x, below_left.y), None);
        // Sanity: the in-bounds occupied origin cell still hits.
        let inside = world_to_pixel(&r, Vec2::splat(0.08));
        assert_eq!(r.pick_node_at(inside.x, inside.y).as_deref(), Some("map"));
    }

    #[test]
    fn pick_2d_tilemap_unhydrated_all_none_never_hits() {
        // An unhydrated map (all-None tiles, as `Tilemap::empty` produces)
        // must not steal picks anywhere inside its AABB.
        let mut r = ViewportRenderer::new(256, 256);
        spawn_tilemap_node(
            &mut r,
            "map",
            Vec2::splat(-0.32),
            glam::UVec2::splat(4),
            16,
            0,
            0,
            acacia_tilemap::Projection::Orthogonal,
        );
        r.configure_editor_camera_2d();

        // Centre of the AABB -> miss because every cell is empty.
        assert_eq!(r.pick_node_at(128.0, 128.0), None);
    }

    #[test]
    fn pick_2d_higher_layer_empty_cell_falls_through_to_lower() {
        // The dogfood scenario: a top-layer tilemap whose clicked cell is empty
        // must fall through to a lower tilemap whose cell at that spot is
        // occupied. Both maps are centred on the origin; the centre pixel lands
        // on cell (2, 2) of each.
        let mut r = ViewportRenderer::new(256, 256);

        // Lower map on layer 0 with cell (2, 2) occupied.
        let lower = spawn_tilemap_node(
            &mut r,
            "lower",
            Vec2::splat(-0.32),
            glam::UVec2::splat(4),
            16,
            0,
            0,
            acacia_tilemap::Projection::Orthogonal,
        );
        occupy_tile(&mut r, lower, 2, 2);

        // Upper map on layer 5 with cell (2, 2) EMPTY (cell (0, 0) occupied
        // elsewhere so the map is hydrated, just transparent at the click).
        let upper = spawn_tilemap_node(
            &mut r,
            "upper",
            Vec2::splat(-0.32),
            glam::UVec2::splat(4),
            16,
            5,
            0,
            acacia_tilemap::Projection::Orthogonal,
        );
        occupy_tile(&mut r, upper, 0, 0);
        r.configure_editor_camera_2d();

        // The empty top cell falls through to the lower map's occupied cell.
        assert_eq!(
            r.pick_node_at(128.0, 128.0).as_deref(),
            Some("lower"),
            "top layer's empty cell must not steal the pick from the lower map"
        );

        // Where the upper map IS occupied (cell 0,0, world centre -0.24,-0.24)
        // it wins on its higher layer.
        let on_upper = world_to_pixel(&r, Vec2::splat(-0.24));
        assert_eq!(
            r.pick_node_at(on_upper.x, on_upper.y).as_deref(),
            Some("upper"),
            "upper map's occupied cell wins on the higher sort layer"
        );
    }

    #[test]
    fn pick_2d_isometric_tilemap_uses_aabb() {
        // Iso cell-precise picking is out of scope: an isometric map still hits
        // anywhere inside its axis-aligned world AABB, even on empty cells.
        let mut r = ViewportRenderer::new(256, 256);
        spawn_tilemap_node(
            &mut r,
            "iso",
            Vec2::splat(-0.32),
            glam::UVec2::splat(4),
            16,
            0,
            0,
            acacia_tilemap::Projection::Isometric,
        );
        r.configure_editor_camera_2d();

        // Centre of the AABB -> hit despite every cell being empty (AABB
        // fallback), in contrast to the orthogonal cell-precise behaviour.
        assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("iso"));
        // Outside the AABB -> miss.
        let outside = world_to_pixel(&r, Vec2::new(2.0, 2.0));
        assert_eq!(r.pick_node_at(outside.x, outside.y), None);
    }

    #[test]
    fn pick_2d_sprite_over_tilemap_higher_layer_wins() {
        let mut r = ViewportRenderer::new(256, 256);

        // Tilemap on layer 0, centered on origin.
        let map_entity = r.app.world.spawn();
        r.app.world.add_component(
            map_entity,
            GlobalTransform2D {
                position: Vec2::splat(-0.32),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );
        let tilemap = acacia_tilemap::Tilemap::empty(
            loaded_tileset_2d(glam::UVec2::splat(16)),
            Handle::<acacia_tilemap::TileData>::new(AssetId::new()),
            glam::UVec2::splat(4),
            0,
            0,
        );
        r.app.world.add_component(map_entity, tilemap);
        r.entity_to_node.insert(map_entity, "map".to_string());

        // Sprite on layer 1, overlapping the tilemap at the origin.
        let sprite =
            acacia_sprite::SpriteRenderer2D::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
                .with_sort_layer(1);
        spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, sprite);
        r.configure_editor_camera_2d();

        assert_eq!(
            r.pick_node_at(128.0, 128.0).as_deref(),
            Some("sprite"),
            "the higher-layer sprite wins over the tilemap underneath"
        );
    }

    #[test]
    fn pick_2d_path_does_not_engage_for_3d_scene() {
        // A pure-3D scene must keep the ray-cast path: no 2D components means
        // has_2d_editor_surface is false and the cube still picks.
        let mut r = ViewportRenderer::new(256, 256);
        let entity = r.app.world.spawn();
        r.app.world.add_component(entity, at(Vec3::ZERO));
        let handle = Handle::<Mesh>::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(cube_mesh());
        r.app.world.add_component(
            entity,
            MeshFilter {
                mesh: handle,
                lod_meshes: Vec::new(),
            },
        );
        r.entity_to_node.insert(entity, "cube".to_string());

        assert!(
            !r.has_2d_editor_surface(),
            "3D scene must not enter 2D mode"
        );
        assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("cube"));
    }

    #[test]
    fn sprite_world_hit_inverse_handles_negative_scale() {
        // A flipped (negative-x scale) sprite still hits through the same
        // inverse: the det sign cancels.
        let size = Vec2::splat(1.0);
        let pivot = Vec2::splat(0.5);
        assert!(sprite_world_hit(
            Vec2::new(0.3, 0.3),
            Vec2::ZERO,
            0.0,
            Vec2::new(-1.0, 1.0),
            size,
            pivot,
        ));
        // Degenerate (zero) scale is a clean miss, never a divide-by-zero hit.
        assert!(!sprite_world_hit(
            Vec2::ZERO,
            Vec2::ZERO,
            0.0,
            Vec2::new(0.0, 1.0),
            size,
            pivot,
        ));
    }

    /// Map a world point to its render-buffer pixel through the configured
    /// editor 2D camera — the inverse of the path `pick_node_at_2d` takes.
    fn world_to_pixel(r: &ViewportRenderer, world: Vec2) -> Vec2 {
        let camera = r
            .app
            .world
            .get_component::<acacia_sprite::Camera2D>(r.editor_camera_2d)
            .copied()
            .expect("editor 2D camera configured");
        let position = r.camera2d_position(r.editor_camera_2d);
        let screen = acacia_sprite::ScreenSize {
            width: r.width,
            height: r.height,
        };
        let ppu = r
            .app
            .world
            .get_resource::<acacia_sprite::PixelsPerUnit>()
            .copied()
            .unwrap_or_default();
        acacia_sprite::world_to_screen(&camera, position, world, &screen, &ppu)
    }
}
