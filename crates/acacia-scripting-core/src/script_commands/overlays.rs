use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::{size_of, MaybeUninit};

use acacia_core::{AssetId, Entity};
use glam::{Quat, Vec2, Vec3};

use crate::types::{
    FfiJoint, FfiLight, FfiLight2D, FfiRigidbody3D, FfiTransform2D, FfiTransform3D,
};

type TilemapTileWrites = HashMap<(u32, u32), Option<u16>>;
type TilemapTileOverlay = HashMap<Entity, TilemapTileWrites>;

/// Per-entity pending transform writes for the currently-dispatching script.
///
/// Each field is `Some` only when this script wrote that field during the
/// current deferred dispatch scope. Mirrors the transform `CoreCommand`
/// value-write variants (`SetPosition`, `SetTransform`) so getters can return
/// read-your-writes results merged field-wise over the live component.
#[derive(Debug, Default, Clone, Copy)]
pub struct PendingTransform {
    pub position: Option<Vec3>,
    pub rotation: Option<Quat>,
    pub scale: Option<Vec3>,
}

/// Per-entity pending 2D transform writes for the currently-dispatching script.
///
/// Mirrors [`PendingTransform`] for `LocalTransform2D` (2D rotation is a scalar
/// in radians). Each field is `Some` only when this script wrote it during the
/// current deferred dispatch scope, so the 2D getters can return
/// read-your-writes results merged field-wise over the live component.
#[derive(Debug, Default, Clone, Copy)]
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
/// replaced the entire camera component. `acacia_render::Camera3D`/`FfiCamera3D`
/// live in the `-ffi`/render crates, so the fields are stored here as primitives
/// (the three projection/clear/render enums as their raw `u8`) to keep this
/// module free of those types; the FFI boundary converts to/from `FfiCamera3D`.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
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
    pub priority: i32,
    pub target_texture: u64,
    pub culling_mask: u32,
    pub enabled: u8,
    pub projection_type: u8,
    pub clear_mode: u8,
    pub render_type: u8,
}

/// Per-entity pending `Rigidbody2D` write for the currently-dispatching script.
///
/// The only deferred 2D-rigidbody value-write (`acacia_rigidbody2d_set`) always
/// replaces the *whole* component, so the overlay mirrors that granularity:
/// presence of an entry means this script replaced the entire `Rigidbody2D`.
/// `Rigidbody2D`/`FfiRigidbody2D` live in the `acacia-physics2d` crate, so the
/// fields are stored here as primitives (mirroring [`PendingCamera3D`]) to keep
/// this module free of those types; the FFI boundary converts to/from
/// `FfiRigidbody2D`.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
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
    pub priority: i32,
    pub enabled: u8,
    pub clear_mode: u8,
}

/// Per-entity pending `SpriteRenderer2D` writes for the currently-dispatching script.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PendingSpriteRenderer {
    pub sprite: Option<AssetId>,
    pub flip_x: Option<bool>,
    pub flip_y: Option<bool>,
    pub visible: Option<bool>,
    pub order_in_layer: Option<i16>,
}

/// Per-entity pending `MeshRenderer3D` writes for the currently-dispatching
/// script. Whole-component writes fill the component fields; field writes set
/// only the touched value.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PendingMeshRenderer {
    pub material: Option<[u8; 16]>,
    pub sort_order: Option<u16>,
    pub enabled: Option<u8>,
    pub sort_layer: Option<u8>,
    pub casts_shadows: Option<u8>,
    pub color: Option<[f32; 4]>,
}

/// Per-entity pending `Decal3D` write for the currently-dispatching script.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PendingDecal {
    pub material: [u8; 16],
    pub priority: i32,
    pub layer_mask: u32,
    pub channels: u8,
    pub enabled: u8,
}

/// Per-entity pending `BillboardRenderer3D` write for the
/// currently-dispatching script.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PendingBillboardRenderer {
    pub material: [u8; 16],
    pub size_x: f32,
    pub size_y: f32,
    pub sort_order: u16,
    pub enabled: u8,
    pub sort_layer: u8,
}

thread_local! {
    static OVERLAY_SCOPE_ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// Phase-wide read-through overlay for successful deferred 3D transform
    /// writes. Cleared when the managed packet scope ends.
    static OVERLAY: RefCell<HashMap<Entity, PendingTransform>> =
        RefCell::new(HashMap::new());
    /// Phase-wide 2D transform overlay; see [`PendingTransform2D`].
    static OVERLAY_2D: RefCell<HashMap<Entity, PendingTransform2D>> =
        RefCell::new(HashMap::new());
    /// Per-script camera overlay; see [`PendingCamera3D`]. Cleared at every
    /// script scope boundary.
    static CAMERA_OVERLAY: RefCell<HashMap<Entity, PendingCamera3D>> =
        RefCell::new(HashMap::new());
    /// Per-script rigidbody overlay. The only deferred rigidbody value-write
    /// (`acacia_rigidbody3d_set`) replaces the whole component, so the overlay
    /// stores the whole pending [`FfiRigidbody3D`]. Cleared at every script
    /// scope boundary.
    static RIGIDBODY_OVERLAY: RefCell<HashMap<Entity, FfiRigidbody3D>> =
        RefCell::new(HashMap::new());
    /// Per-script 2D rigidbody overlay; see [`PendingRigidbody2D`]. Cleared at
    /// every script scope boundary.
    static RIGIDBODY_2D_OVERLAY: RefCell<HashMap<Entity, PendingRigidbody2D>> =
        RefCell::new(HashMap::new());
    /// Per-script 2D camera overlay; see [`PendingCamera2D`]. Cleared at every
    /// script scope boundary.
    static CAMERA_2D_OVERLAY: RefCell<HashMap<Entity, PendingCamera2D>> =
        RefCell::new(HashMap::new());
    /// Per-script sprite-renderer overlay; see [`PendingSpriteRenderer`].
    static SPRITE_RENDERER_OVERLAY: RefCell<HashMap<Entity, PendingSpriteRenderer>> =
        RefCell::new(HashMap::new());
    /// Per-script tilemap tile overlay: pending `acacia_tilemap_set_tile`
    /// writes keyed by cell, `None` meaning "clear the cell". Cleared
    /// alongside [`OVERLAY`] at every script scope boundary.
    static TILEMAP_TILE_OVERLAY: RefCell<TilemapTileOverlay> =
        RefCell::new(HashMap::new());
    /// Per-script 3D light overlay. The only deferred light value-write
    /// (`acacia_light_set`) replaces the whole component, so the overlay stores
    /// the whole pending [`FfiLight`]. Cleared at every script scope boundary.
    static LIGHT_OVERLAY: RefCell<HashMap<Entity, FfiLight>> = RefCell::new(HashMap::new());
    /// Per-script 2D light overlay. The only deferred 2D-light value-write
    /// (`acacia_light2d_set`) replaces the whole component, so the overlay stores
    /// the whole pending [`FfiLight2D`]. Cleared at every script scope boundary.
    static LIGHT_2D_OVERLAY: RefCell<HashMap<Entity, FfiLight2D>> = RefCell::new(HashMap::new());
    /// Per-script 2D shadow-caster overlay. The deferred shadow-caster writes
    /// (`acacia_shadow_caster2d_set`, `acacia_shadow_caster2d_clear`) replace the
    /// whole polygon, so the overlay stores the pending vertex buffer. Cleared
    /// at every script scope boundary.
    static SHADOW_CASTER_2D_OVERLAY: RefCell<HashMap<Entity, Vec<Vec2>>> =
        RefCell::new(HashMap::new());
    static BYTE_OVERLAY: RefCell<HashMap<(Entity, &'static str), Vec<u8>>> =
        RefCell::new(HashMap::new());
    static NAME_OVERLAY: RefCell<HashMap<Entity, String>> = RefCell::new(HashMap::new());
    static ACTIVE_OVERLAY: RefCell<HashMap<Entity, bool>> = RefCell::new(HashMap::new());
    static PARENT_OVERLAY: RefCell<HashMap<Entity, Option<Entity>>> = RefCell::new(HashMap::new());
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
include!("overlays/generic_and_render.rs");
