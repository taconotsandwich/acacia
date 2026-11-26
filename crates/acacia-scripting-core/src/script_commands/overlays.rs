use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

#[cfg(feature = "dimension-2d")]
use acacia_core::AssetId;
use acacia_core::Entity;
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::{Quat, Vec3};

#[cfg(feature = "dimension-3d")]
use crate::types::{FfiJoint, FfiLight, FfiRigidbody3D, FfiTransform3D};
#[cfg(feature = "dimension-2d")]
use crate::types::{FfiLight2D, FfiTransform2D};

#[cfg(feature = "dimension-2d")]
type TilemapTileWrites = HashMap<(i32, i32), Option<u32>>;
#[cfg(feature = "dimension-2d")]
type TilemapTileOverlay = HashMap<Entity, TilemapTileWrites>;
type GenericOverlayKey = (Entity, &'static str);
type TypedOverlay = HashMap<GenericOverlayKey, Box<dyn Any>>;

/// Per-entity pending transform writes for the currently-dispatching script.
///
/// Each field is `Some` only when this script wrote that field during the
/// current deferred dispatch scope. Mirrors the transform `CoreCommand`
/// value-write variants (`SetPosition`, `SetTransform`) so getters can return
/// read-your-writes results merged field-wise over the live component.
#[derive(Debug, Default, Clone, Copy)]
#[cfg(feature = "dimension-3d")]
pub struct PendingTransform3D {
    pub position: Option<Vec3>,
    pub rotation: Option<Quat>,
    pub scale: Option<Vec3>,
}

/// Per-entity pending 2D transform writes for the currently-dispatching script.
///
/// Mirrors [`PendingTransform3D`] for `LocalTransform2D` (2D rotation is a scalar
/// in radians). Each field is `Some` only when this script wrote it during the
/// current deferred dispatch scope, so the 2D getters can return
/// read-your-writes results merged field-wise over the live component.
#[derive(Debug, Default, Clone, Copy)]
#[cfg(feature = "dimension-2d")]
pub struct PendingTransform2D {
    pub position: Option<Vec2>,
    pub rotation: Option<f32>,
    pub scale: Option<Vec2>,
}

/// Per-entity pending camera writes for the currently-dispatching script.
///
/// The deferred camera setters (`acacia_camera3d_set`, `acacia_camera3d_set_culling_mask`)
/// always enqueue a *whole-component* write (`DomainCommand::SetCamera3D`), so the
/// overlay mirrors that granularity: presence of an entry means this script
/// replaced the entire camera component. `acacia_render3d::Camera3D`/`FfiCamera3D`
/// live in the `-ffi`/render crates, so the fields are stored here as primitives
/// (the projection, clear, render, exposure-mode and metering enums and the
/// effect bits as their raw `u8`) to keep this module free of those types; the
/// FFI boundary converts to/from `FfiCamera3D`.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
#[cfg(feature = "dimension-3d")]
pub struct PendingCamera3D {
    pub fov: f32,
    pub aspect: f32,
    pub orthographic_size: f32,
    pub near: f32,
    pub far: f32,
    pub clear_color_r: f32,
    pub clear_color_g: f32,
    pub clear_color_b: f32,
    pub clear_color_a: f32,
    pub viewport_x: f32,
    pub viewport_y: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub exposure_ev100: f32,
    pub exposure_compensation: f32,
    pub exposure_min_ev100: f32,
    pub exposure_max_ev100: f32,
    pub exposure_dark_to_light_speed: f32,
    pub exposure_light_to_dark_speed: f32,
    pub exposure_low_percent: f32,
    pub exposure_high_percent: f32,
    pub lens_sensor_height: f32,
    pub lens_aperture: f32,
    pub lens_focus_distance: f32,
    pub lens_blade_rotation: f32,
    pub shutter_time: f32,
    pub iso: f32,
    pub priority: i32,
    pub target_texture: u64,
    pub culling_mask: u32,
    pub lens_blade_count: u32,
    pub zone_layers: u32,
    pub projection_type: u8,
    pub clear_mode: u8,
    pub render_type: u8,
    pub exposure_mode: u8,
    pub environment_effects: u8,
    pub has_exposure_mode: u8,
    pub exposure_metering: u8,
    pub effects: u8,
    pub renderer_id: [u8; 16],
}

/// Per-entity pending `Rigidbody2D` write for the currently-dispatching script.
///
/// The only deferred 2D-rigidbody value-write (`acacia_rigidbody2d_set`) always
/// replaces the *whole* component, so the overlay mirrors that granularity:
/// presence of an entry means this script replaced the entire `Rigidbody2D`.
/// `Rigidbody2D` lives in `acacia-physics2d` and `FfiRigidbody2D` in
/// `acacia-physics2d-ffi`, so the fields are stored here as primitives
/// (mirroring [`PendingCamera3D`]) to keep this module free of those types; the
/// FFI boundary converts to/from `FfiRigidbody2D`.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
#[cfg(feature = "dimension-2d")]
pub struct PendingRigidbody2D {
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub mass_override: f32,
    pub world_id: u32,
    pub freeze_position_x: u8,
    pub freeze_position_y: u8,
    pub body_type: u8,
    pub freeze_rotation: u8,
    pub ccd_enabled: u8,
    pub has_mass_override: u8,
    pub interpolation: u8,
}

/// Per-entity pending `Camera2D` write for the currently-dispatching script.
///
/// The only deferred 2D-camera value-write (`acacia_camera2d_set`) always
/// replaces the *whole* component, so the overlay mirrors that granularity:
/// presence of an entry means this script replaced the entire `Camera2D`.
/// `Camera2D` (`acacia_render2d::Camera2D`) lives in a crate this module cannot
/// depend on, so the fields are stored here as primitives (mirroring
/// [`PendingCamera3D`]/[`PendingRigidbody2D`]); the FFI boundary converts to/from
/// the layout-compatible `FfiCamera2D`.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
#[cfg(feature = "dimension-2d")]
pub struct PendingCamera2D {
    pub zoom: f32,
    pub background_color_r: f32,
    pub background_color_g: f32,
    pub background_color_b: f32,
    pub background_color_a: f32,
    pub viewport_x: f32,
    pub viewport_y: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub target_texture: u64,
    pub culling_mask: u32,
    pub zone_layers: u32,
    pub priority: i32,
    pub clear_mode: u8,
    pub renderer_id: [u8; 16],
}

/// Per-entity pending `SpriteRenderer` writes for the currently-dispatching script.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
#[cfg(feature = "dimension-2d")]
pub struct PendingSpriteRenderer {
    pub present: Option<bool>,
    pub sprite: Option<AssetId>,
    pub color: Option<[f32; 4]>,
    pub fill: Option<[f32; 4]>,
    pub flip_x: Option<bool>,
    pub flip_y: Option<bool>,
    pub visible: Option<bool>,
    pub order_in_layer: Option<i16>,
}

/// Per-entity pending `MeshRenderer3D` writes for the currently-dispatching
/// script. Whole-component writes fill the component fields; field writes set
/// only the touched value.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
#[cfg(feature = "dimension-3d")]
pub struct PendingMeshRenderer {
    pub material: Option<[u8; 16]>,
    pub sort_order: Option<u16>,
    pub sort_layer: Option<u8>,
    pub casts_shadows: Option<u8>,
    pub global_illumination: Option<u8>,
    pub lightmap_scale: Option<f32>,
    pub color: Option<[f32; 4]>,
}

/// Per-entity pending `Decal` write for the currently-dispatching script.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
#[cfg(feature = "dimension-3d")]
pub struct PendingDecal {
    pub material: [u8; 16],
    pub priority: i32,
    pub layer_mask: u32,
    pub channels: u8,
}

/// Per-entity pending `BillboardRenderer` write for the
/// currently-dispatching script.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
#[cfg(feature = "dimension-3d")]
pub struct PendingBillboardRenderer {
    pub material: [u8; 16],
    pub size_x: f32,
    pub size_y: f32,
    pub sort_order: u16,
    pub sort_layer: u8,
}

thread_local! {
    static OVERLAY_SCOPE_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static BYTE_OVERLAY: RefCell<HashMap<GenericOverlayKey, Vec<u8>>> =
        RefCell::new(HashMap::new());
    static TYPED_OVERLAY: RefCell<TypedOverlay> = RefCell::new(HashMap::new());
    static NAME_OVERLAY: RefCell<HashMap<Entity, String>> = RefCell::new(HashMap::new());
    static COMPONENT_ENABLED_OVERLAY: RefCell<HashMap<(Entity, acacia_core::ComponentTypeId), bool>> = RefCell::new(HashMap::new());
    static ACTIVE_OVERLAY: RefCell<HashMap<Entity, bool>> = RefCell::new(HashMap::new());
    static PARENT_OVERLAY: RefCell<HashMap<Entity, Option<Entity>>> = RefCell::new(HashMap::new());
}

#[cfg(feature = "dimension-2d")]
thread_local! {
    static OVERLAY_2D: RefCell<HashMap<Entity, PendingTransform2D>> =
        RefCell::new(HashMap::new());
    static RIGIDBODY_2D_OVERLAY: RefCell<HashMap<Entity, PendingRigidbody2D>> =
        RefCell::new(HashMap::new());
    static CAMERA_2D_OVERLAY: RefCell<HashMap<Entity, PendingCamera2D>> =
        RefCell::new(HashMap::new());
    static SPRITE_RENDERER_OVERLAY: RefCell<HashMap<Entity, PendingSpriteRenderer>> =
        RefCell::new(HashMap::new());
    static TILEMAP_TILE_OVERLAY: RefCell<TilemapTileOverlay> =
        RefCell::new(HashMap::new());
    static LIGHT_2D_OVERLAY: RefCell<HashMap<Entity, FfiLight2D>> = RefCell::new(HashMap::new());
    static SHADOW_CASTER_2D_OVERLAY: RefCell<HashMap<Entity, Vec<Vec2>>> =
        RefCell::new(HashMap::new());
}

#[cfg(feature = "dimension-3d")]
thread_local! {
    static OVERLAY: RefCell<HashMap<Entity, PendingTransform3D>> = RefCell::new(HashMap::new());
    static CAMERA_OVERLAY: RefCell<HashMap<Entity, PendingCamera3D>> =
        RefCell::new(HashMap::new());
    static RIGIDBODY_OVERLAY: RefCell<HashMap<Entity, FfiRigidbody3D>> =
        RefCell::new(HashMap::new());
    static LIGHT_OVERLAY: RefCell<HashMap<Entity, FfiLight>> = RefCell::new(HashMap::new());
    static JOINT_OVERLAY: RefCell<HashMap<Entity, Option<FfiJoint>>> = RefCell::new(HashMap::new());
    static MESH_RENDERER_OVERLAY: RefCell<HashMap<Entity, PendingMeshRenderer>> =
        RefCell::new(HashMap::new());
    static DECAL_OVERLAY: RefCell<HashMap<Entity, PendingDecal>> =
        RefCell::new(HashMap::new());
    static BILLBOARD_RENDERER_OVERLAY: RefCell<HashMap<Entity, PendingBillboardRenderer>> =
        RefCell::new(HashMap::new());
    static MESH_FILTER_OVERLAY: RefCell<HashMap<Entity, [u8; 16]>> = RefCell::new(HashMap::new());
    static BLEND_SHAPE_OVERLAY: RefCell<HashMap<Entity, HashMap<String, f32>>> =
        RefCell::new(HashMap::new());
}

include!("overlays/lifecycle_and_transforms.rs");
include!("overlays/components.rs");
#[path = "overlays/generic_and_render.rs"]
mod generic_and_render;
pub use generic_and_render::*;
