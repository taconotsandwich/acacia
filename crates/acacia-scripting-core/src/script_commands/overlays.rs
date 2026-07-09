use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::{size_of, MaybeUninit};

use acacia_core::{AssetId, Entity};
use glam::{Quat, Vec2, Vec3};

use crate::types::{
    FfiJoint, FfiLight, FfiLight2D, FfiRigidbody3D, FfiTransform2D, FfiTransform3D,
};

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
    /// Read-through overlay holding ONLY the currently-dispatching script's
    /// pending writes. Cleared at each script scope boundary so cross-script
    /// reads see the start-of-phase snapshot, never another script's pending
    /// writes.
    static OVERLAY: RefCell<HashMap<Entity, PendingTransform>> =
        RefCell::new(HashMap::new());
    /// Per-script 2D transform overlay; see [`PendingTransform2D`]. Cleared
    /// alongside [`OVERLAY`] at every script scope boundary.
    static OVERLAY_2D: RefCell<HashMap<Entity, PendingTransform2D>> =
        RefCell::new(HashMap::new());
    /// Per-script camera overlay; see [`PendingCamera3D`]. Cleared alongside
    /// [`OVERLAY`] at every script scope boundary.
    static CAMERA_OVERLAY: RefCell<HashMap<Entity, PendingCamera3D>> =
        RefCell::new(HashMap::new());
    /// Per-script rigidbody overlay. The only deferred rigidbody value-write
    /// (`acacia_rigidbody3d_set`) replaces the whole component, so the overlay
    /// stores the whole pending [`FfiRigidbody3D`]. Cleared alongside [`OVERLAY`]
    /// at every script scope boundary.
    static RIGIDBODY_OVERLAY: RefCell<HashMap<Entity, FfiRigidbody3D>> =
        RefCell::new(HashMap::new());
    /// Per-script 2D rigidbody overlay; see [`PendingRigidbody2D`]. Cleared
    /// alongside [`OVERLAY`] at every script scope boundary.
    static RIGIDBODY_2D_OVERLAY: RefCell<HashMap<Entity, PendingRigidbody2D>> =
        RefCell::new(HashMap::new());
    /// Per-script 2D camera overlay; see [`PendingCamera2D`]. Cleared alongside
    /// [`OVERLAY`] at every script scope boundary.
    static CAMERA_2D_OVERLAY: RefCell<HashMap<Entity, PendingCamera2D>> =
        RefCell::new(HashMap::new());
    /// Per-script sprite-renderer overlay; see [`PendingSpriteRenderer`].
    static SPRITE_RENDERER_OVERLAY: RefCell<HashMap<Entity, PendingSpriteRenderer>> =
        RefCell::new(HashMap::new());
    /// Per-script tilemap tile overlay: pending `acacia_tilemap_set_tile`
    /// writes keyed by cell, `None` meaning "clear the cell". Cleared
    /// alongside [`OVERLAY`] at every script scope boundary.
    static TILEMAP_TILE_OVERLAY: RefCell<HashMap<Entity, HashMap<(u32, u32), Option<u16>>>> =
        RefCell::new(HashMap::new());
    /// Per-script 3D light overlay. The only deferred light value-write
    /// (`acacia_light_set`) replaces the whole component, so the overlay stores
    /// the whole pending [`FfiLight`]. Cleared alongside [`OVERLAY`] at every
    /// script scope boundary.
    static LIGHT_OVERLAY: RefCell<HashMap<Entity, FfiLight>> = RefCell::new(HashMap::new());
    /// Per-script 2D light overlay. The only deferred 2D-light value-write
    /// (`acacia_light2d_set`) replaces the whole component, so the overlay stores
    /// the whole pending [`FfiLight2D`]. Cleared alongside [`OVERLAY`] at every
    /// script scope boundary.
    static LIGHT_2D_OVERLAY: RefCell<HashMap<Entity, FfiLight2D>> = RefCell::new(HashMap::new());
    /// Per-script 2D shadow-caster overlay. The deferred shadow-caster writes
    /// (`acacia_shadow_caster2d_set`, `acacia_shadow_caster2d_clear`) replace the
    /// whole polygon, so the overlay stores the pending vertex buffer. Cleared
    /// alongside [`OVERLAY`] at every script scope boundary.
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

/// Begin a per-script overlay scope, discarding any prior script's pending
/// writes. Call immediately before invoking a script's callback.
pub fn begin_script_overlay() {
    OVERLAY.with(|o| o.borrow_mut().clear());
    OVERLAY_2D.with(|o| o.borrow_mut().clear());
    CAMERA_OVERLAY.with(|o| o.borrow_mut().clear());
    RIGIDBODY_OVERLAY.with(|o| o.borrow_mut().clear());
    RIGIDBODY_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    CAMERA_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    SPRITE_RENDERER_OVERLAY.with(|o| o.borrow_mut().clear());
    TILEMAP_TILE_OVERLAY.with(|o| o.borrow_mut().clear());
    LIGHT_OVERLAY.with(|o| o.borrow_mut().clear());
    LIGHT_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    SHADOW_CASTER_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    BYTE_OVERLAY.with(|o| o.borrow_mut().clear());
    NAME_OVERLAY.with(|o| o.borrow_mut().clear());
    ACTIVE_OVERLAY.with(|o| o.borrow_mut().clear());
    PARENT_OVERLAY.with(|o| o.borrow_mut().clear());
    JOINT_OVERLAY.with(|o| o.borrow_mut().clear());
    MESH_RENDERER_OVERLAY.with(|o| o.borrow_mut().clear());
    DECAL_OVERLAY.with(|o| o.borrow_mut().clear());
    BILLBOARD_RENDERER_OVERLAY.with(|o| o.borrow_mut().clear());
    MESH_FILTER_OVERLAY.with(|o| o.borrow_mut().clear());
    BLEND_SHAPE_OVERLAY.with(|o| o.borrow_mut().clear());
}

/// End the current per-script overlay scope, discarding this script's pending
/// writes. Call immediately after a script's callback returns.
pub fn end_script_overlay() {
    OVERLAY.with(|o| o.borrow_mut().clear());
    OVERLAY_2D.with(|o| o.borrow_mut().clear());
    CAMERA_OVERLAY.with(|o| o.borrow_mut().clear());
    RIGIDBODY_OVERLAY.with(|o| o.borrow_mut().clear());
    RIGIDBODY_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    CAMERA_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    SPRITE_RENDERER_OVERLAY.with(|o| o.borrow_mut().clear());
    TILEMAP_TILE_OVERLAY.with(|o| o.borrow_mut().clear());
    LIGHT_OVERLAY.with(|o| o.borrow_mut().clear());
    LIGHT_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    SHADOW_CASTER_2D_OVERLAY.with(|o| o.borrow_mut().clear());
    BYTE_OVERLAY.with(|o| o.borrow_mut().clear());
    NAME_OVERLAY.with(|o| o.borrow_mut().clear());
    ACTIVE_OVERLAY.with(|o| o.borrow_mut().clear());
    PARENT_OVERLAY.with(|o| o.borrow_mut().clear());
    JOINT_OVERLAY.with(|o| o.borrow_mut().clear());
    MESH_RENDERER_OVERLAY.with(|o| o.borrow_mut().clear());
    DECAL_OVERLAY.with(|o| o.borrow_mut().clear());
    BILLBOARD_RENDERER_OVERLAY.with(|o| o.borrow_mut().clear());
    MESH_FILTER_OVERLAY.with(|o| o.borrow_mut().clear());
    BLEND_SHAPE_OVERLAY.with(|o| o.borrow_mut().clear());
}

/// Record a pending full-transform write into the overlay (from `SetTransform`).
pub fn overlay_record_transform(entity: Entity, transform: FfiTransform3D) {
    OVERLAY.with(|o| {
        let mut map = o.borrow_mut();
        let entry = map.entry(entity).or_default();
        entry.position = Some(transform.position.into());
        entry.rotation = Some(transform.rotation.into());
        entry.scale = Some(transform.scale.into());
    });
}

/// Record a pending position write into the overlay (from `SetPosition`).
pub fn overlay_record_position(entity: Entity, position: Vec3) {
    OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().position = Some(position);
    });
}

/// Return this script's pending transform writes for `entity`, if any.
pub fn overlay_get(entity: Entity) -> Option<PendingTransform> {
    OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// `true` when no pending 3D transform *or* parent writes exist this frame.
///
/// The world-space read-through walks the ancestor chain merging both the
/// transform overlay (translation/rotation/scale) and the parent overlay
/// (pending reparents change the chain shape). When both are empty the walk
/// cannot find any dirty ancestor, so the getters can skip it entirely and
/// return the live `GlobalTransform3D`. This is the cheap guard for the
/// hot, no-writes-anywhere frame.
pub fn transform_or_parent_overlay_is_empty() -> bool {
    OVERLAY.with(|o| o.borrow().is_empty()) && PARENT_OVERLAY.with(|o| o.borrow().is_empty())
}

/// Record a pending full 2D-transform write into the overlay (from `SetTransform2D`).
pub fn overlay_record_transform_2d(entity: Entity, transform: FfiTransform2D) {
    OVERLAY_2D.with(|o| {
        let mut map = o.borrow_mut();
        let entry = map.entry(entity).or_default();
        entry.position = Some(Vec2::new(transform.position.x, transform.position.y));
        entry.rotation = Some(transform.rotation);
        entry.scale = Some(Vec2::new(transform.scale.x, transform.scale.y));
    });
}

/// Record a pending 2D position write into the overlay (from `SetPosition2D`).
pub fn overlay_record_position_2d(entity: Entity, position: Vec2) {
    OVERLAY_2D.with(|o| {
        o.borrow_mut().entry(entity).or_default().position = Some(position);
    });
}

/// Record a pending 2D rotation write into the overlay (from `SetRotation2D`).
pub fn overlay_record_rotation_2d(entity: Entity, rotation: f32) {
    OVERLAY_2D.with(|o| {
        o.borrow_mut().entry(entity).or_default().rotation = Some(rotation);
    });
}

/// Return this script's pending 2D transform writes for `entity`, if any.
pub fn overlay_get_2d(entity: Entity) -> Option<PendingTransform2D> {
    OVERLAY_2D.with(|o| o.borrow().get(&entity).copied())
}

/// `true` when no pending 2D transform *or* parent writes exist this frame.
///
/// The 2D analog of [`transform_or_parent_overlay_is_empty`]. The 2D
/// world-space read-through walks the ancestor chain merging both the 2D
/// transform overlay (translation/rotation/scale) and the parent overlay
/// (pending reparents change the chain shape; 2D hierarchy uses the same
/// `Parent`/`Children` components as 3D). When both are empty the walk cannot
/// find any dirty ancestor, so the getters can skip it and return the live
/// `GlobalTransform2D`. This is the cheap guard for the hot, no-2D-writes frame.
///
/// A pending *3D* transform overlay cannot affect a 2D descendant's
/// `GlobalTransform2D` — 2D propagation only composes `LocalTransform2D` chains
/// through `GlobalTransform2D` and never reads `GlobalTransform3D`, and an
/// entity's archetype is either 2D or 3D, never both — so this guard
/// deliberately ignores the 3D transform overlay.
pub fn transform_2d_or_parent_overlay_is_empty() -> bool {
    OVERLAY_2D.with(|o| o.borrow().is_empty()) && PARENT_OVERLAY.with(|o| o.borrow().is_empty())
}

/// Record a pending whole-camera write into the overlay (from `SetCamera3D`).
pub fn overlay_record_camera(entity: Entity, camera: PendingCamera3D) {
    CAMERA_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, camera);
    });
}

/// Return this script's pending camera write for `entity`, if any.
pub fn overlay_get_camera(entity: Entity) -> Option<PendingCamera3D> {
    CAMERA_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending whole-rigidbody write into the overlay (from `SetRigidbody3D`).
pub fn overlay_record_rigidbody(entity: Entity, rigidbody: FfiRigidbody3D) {
    RIGIDBODY_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, rigidbody);
    });
}

/// Return this script's pending rigidbody write for `entity`, if any.
pub fn overlay_get_rigidbody(entity: Entity) -> Option<FfiRigidbody3D> {
    RIGIDBODY_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending whole-`Rigidbody2D` write into the overlay (from the 2D
/// `acacia_rigidbody2d_set`).
pub fn overlay_record_rigidbody_2d(entity: Entity, rigidbody: PendingRigidbody2D) {
    RIGIDBODY_2D_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, rigidbody);
    });
}

/// Return this script's pending `Rigidbody2D` write for `entity`, if any.
pub fn overlay_get_rigidbody_2d(entity: Entity) -> Option<PendingRigidbody2D> {
    RIGIDBODY_2D_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending whole-`Camera2D` write into the overlay (from the 2D
/// `acacia_camera2d_set`).
pub fn overlay_record_camera_2d(entity: Entity, camera: PendingCamera2D) {
    CAMERA_2D_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, camera);
    });
}

/// Return this script's pending `Camera2D` write for `entity`, if any.
pub fn overlay_get_camera_2d(entity: Entity) -> Option<PendingCamera2D> {
    CAMERA_2D_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

pub fn overlay_record_sprite_renderer_sprite(entity: Entity, sprite: AssetId) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().sprite = Some(sprite);
    });
}

pub fn overlay_record_sprite_renderer_flip_x(entity: Entity, flip: bool) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().flip_x = Some(flip);
    });
}

pub fn overlay_record_sprite_renderer_flip_y(entity: Entity, flip: bool) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().flip_y = Some(flip);
    });
}

pub fn overlay_record_sprite_renderer_visible(entity: Entity, visible: bool) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().visible = Some(visible);
    });
}

pub fn overlay_record_sprite_renderer_order(entity: Entity, order: i16) {
    SPRITE_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().order_in_layer = Some(order);
    });
}

pub fn overlay_get_sprite_renderer(entity: Entity) -> Option<PendingSpriteRenderer> {
    SPRITE_RENDERER_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending tilemap tile write into the overlay (from
/// `acacia_tilemap_set_tile`). `None` clears the cell.
pub fn overlay_record_tilemap_tile(entity: Entity, x: u32, y: u32, tile: Option<u16>) {
    TILEMAP_TILE_OVERLAY.with(|o| {
        o.borrow_mut()
            .entry(entity)
            .or_default()
            .insert((x, y), tile);
    });
}

/// Return this script's pending tile write for `entity` at `(x, y)`, if any.
/// `Some(None)` means the script cleared the cell this dispatch.
pub fn overlay_get_tilemap_tile(entity: Entity, x: u32, y: u32) -> Option<Option<u16>> {
    TILEMAP_TILE_OVERLAY.with(|o| {
        o.borrow()
            .get(&entity)
            .and_then(|m| m.get(&(x, y)))
            .copied()
    })
}

/// Record a pending whole-light write into the overlay (from `acacia_light_set`).
pub fn overlay_record_light(entity: Entity, light: FfiLight) {
    LIGHT_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, light);
    });
}

/// Return this script's pending 3D light write for `entity`, if any.
pub fn overlay_get_light(entity: Entity) -> Option<FfiLight> {
    LIGHT_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending whole 2D-light write into the overlay (from
/// `acacia_light2d_set`).
pub fn overlay_record_light2d(entity: Entity, light: FfiLight2D) {
    LIGHT_2D_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, light);
    });
}

/// Return this script's pending 2D light write for `entity`, if any.
pub fn overlay_get_light2d(entity: Entity) -> Option<FfiLight2D> {
    LIGHT_2D_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

/// Record a pending 2D shadow-caster polygon write into the overlay (from
/// `acacia_shadow_caster2d_set` / `acacia_shadow_caster2d_clear`).
pub fn overlay_record_shadow_caster2d(entity: Entity, shape: Vec<Vec2>) {
    SHADOW_CASTER_2D_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, shape);
    });
}

/// Return this script's pending 2D shadow-caster polygon for `entity`, if any.
pub fn overlay_get_shadow_caster2d(entity: Entity) -> Option<Vec<Vec2>> {
    SHADOW_CASTER_2D_OVERLAY.with(|o| o.borrow().get(&entity).cloned())
}

/// Record an arbitrary FFI value into the current script's read-through
/// overlay. The `key` must be unique for the logical value, for example
/// `"acacia.collider3d.box"`.
pub fn overlay_record_value<T: Copy>(entity: Entity, key: &'static str, value: T) {
    let ptr = &value as *const T as *const u8;
    let bytes = unsafe { std::slice::from_raw_parts(ptr, size_of::<T>()) }.to_vec();
    BYTE_OVERLAY.with(|o| {
        o.borrow_mut().insert((entity, key), bytes);
    });
}

/// Record arbitrary bytes into the current script's read-through overlay.
pub fn overlay_record_bytes(entity: Entity, key: &'static str, bytes: Vec<u8>) {
    BYTE_OVERLAY.with(|o| {
        o.borrow_mut().insert((entity, key), bytes);
    });
}

/// Return an arbitrary FFI value from the current script's read-through
/// overlay, if present and size-compatible with `T`.
pub fn overlay_get_value<T: Copy>(entity: Entity, key: &'static str) -> Option<T> {
    BYTE_OVERLAY.with(|o| {
        let map = o.borrow();
        let bytes = map.get(&(entity, key))?;
        if bytes.len() != size_of::<T>() {
            return None;
        }

        let mut value = MaybeUninit::<T>::uninit();
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                value.as_mut_ptr() as *mut u8,
                bytes.len(),
            );
            Some(value.assume_init())
        }
    })
}

/// Return arbitrary bytes from the current script's read-through overlay.
pub fn overlay_get_bytes(entity: Entity, key: &'static str) -> Option<Vec<u8>> {
    BYTE_OVERLAY.with(|o| o.borrow().get(&(entity, key)).cloned())
}

pub fn overlay_record_name(entity: Entity, name: String) {
    NAME_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, name);
    });
}

pub fn overlay_get_name(entity: Entity) -> Option<String> {
    NAME_OVERLAY.with(|o| o.borrow().get(&entity).cloned())
}

pub fn overlay_record_active(entity: Entity, active: bool) {
    ACTIVE_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, active);
    });
}

pub fn overlay_get_active(entity: Entity) -> Option<bool> {
    ACTIVE_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

pub fn overlay_record_parent(entity: Entity, parent: Option<Entity>) {
    PARENT_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, parent);
    });
}

/// The outer `Option` distinguishes no pending parent write from a pending
/// "remove parent" write.
pub fn overlay_get_parent(entity: Entity) -> Option<Option<Entity>> {
    PARENT_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

pub fn overlay_record_joint(entity: Entity, joint: FfiJoint) {
    JOINT_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, Some(joint));
    });
}

pub fn overlay_record_joint_removed(entity: Entity) {
    JOINT_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, None);
    });
}

/// The outer `Option` distinguishes no pending joint write from a pending
/// remove.
pub fn overlay_get_joint(entity: Entity) -> Option<Option<FfiJoint>> {
    JOINT_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

pub fn overlay_record_mesh_renderer(
    entity: Entity,
    material: [u8; 16],
    sort_order: u16,
    enabled: u8,
    sort_layer: u8,
    casts_shadows: u8,
) {
    MESH_RENDERER_OVERLAY.with(|o| {
        let mut map = o.borrow_mut();
        let entry = map.entry(entity).or_default();
        entry.material = Some(material);
        entry.sort_order = Some(sort_order);
        entry.enabled = Some(enabled);
        entry.sort_layer = Some(sort_layer);
        entry.casts_shadows = Some(casts_shadows);
    });
}

pub fn overlay_record_mesh_renderer_color(entity: Entity, color: [f32; 4]) {
    MESH_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().entry(entity).or_default().color = Some(color);
    });
}

pub fn overlay_get_mesh_renderer(entity: Entity) -> Option<PendingMeshRenderer> {
    MESH_RENDERER_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

pub fn overlay_record_decal(entity: Entity, decal: PendingDecal) {
    DECAL_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, decal);
    });
}

pub fn overlay_get_decal(entity: Entity) -> Option<PendingDecal> {
    DECAL_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

pub fn overlay_record_billboard_renderer(entity: Entity, renderer: PendingBillboardRenderer) {
    BILLBOARD_RENDERER_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, renderer);
    });
}

pub fn overlay_get_billboard_renderer(entity: Entity) -> Option<PendingBillboardRenderer> {
    BILLBOARD_RENDERER_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

pub fn overlay_record_mesh_filter(entity: Entity, mesh: [u8; 16]) {
    MESH_FILTER_OVERLAY.with(|o| {
        o.borrow_mut().insert(entity, mesh);
    });
}

pub fn overlay_get_mesh_filter(entity: Entity) -> Option<[u8; 16]> {
    MESH_FILTER_OVERLAY.with(|o| o.borrow().get(&entity).copied())
}

pub fn overlay_record_blend_shape_weight(entity: Entity, name: &str, weight: f32) {
    BLEND_SHAPE_OVERLAY.with(|o| {
        o.borrow_mut()
            .entry(entity)
            .or_default()
            .insert(name.to_string(), weight);
    });
}

pub fn overlay_get_blend_shape_weight(entity: Entity, name: &str) -> Option<f32> {
    BLEND_SHAPE_OVERLAY.with(|o| o.borrow().get(&entity).and_then(|m| m.get(name).copied()))
}
