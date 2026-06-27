use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::{size_of, MaybeUninit};

use crate::types::{
    FfiJoint, FfiLight, FfiLight2D, FfiRigidbody3D, FfiTransform2D, FfiTransform3D,
};
use acacia_core::{AssetId, ComponentTypeId, Entity};
use glam::{Quat, Vec2, Vec3};

/// A deferred command recorded during script dispatch (core ECS operations only).
#[derive(Debug)]
pub enum CoreCommand {
    Despawn(Entity),
    SetParent {
        child: Entity,
        parent: Entity,
    },
    RemoveParent(Entity),
    InsertComponentById {
        entity: Entity,
        component_id: ComponentTypeId,
        data: Vec<u8>,
    },
    RemoveComponentById {
        entity: Entity,
        component_id: ComponentTypeId,
    },
    SetActive {
        entity: Entity,
        active: bool,
    },
    SetTransform {
        entity: Entity,
        transform: FfiTransform3D,
    },
    SetPosition {
        entity: Entity,
        position: [f32; 3],
    },
    SetTransform2D {
        entity: Entity,
        transform: FfiTransform2D,
    },
    SetPosition2D {
        entity: Entity,
        position: [f32; 2],
    },
    SetRotation2D {
        entity: Entity,
        rotation: f32,
    },
    SetCamera2D {
        entity: Entity,
        camera: PendingCamera2D,
    },
    SetName {
        entity: Entity,
        name: String,
    },
    AddInstanceById {
        entity: Entity,
        component_id: ComponentTypeId,
        data: Vec<u8>,
    },
    RemoveInstanceById {
        entity: Entity,
        component_id: ComponentTypeId,
        extra_index: usize,
    },
}

thread_local! {
    static DEFERRED: Cell<bool> = const { Cell::new(false) };
    static COMMANDS: RefCell<Vec<CoreCommand>> = const { RefCell::new(Vec::new()) };
    static WORLD_COMMANDS: RefCell<Vec<WorldCommand>> = const { RefCell::new(Vec::new()) };
}

pub type WorldCommand = Box<dyn FnOnce(&mut acacia_ecs::World)>;

/// Returns `true` if structural FFI calls should be deferred.
pub fn is_deferred() -> bool {
    DEFERRED.with(|d| d.get())
}

/// Enable deferred mode.
pub fn enter_deferred() {
    DEFERRED.with(|d| d.set(true));
}

/// Disable deferred mode.
pub fn exit_deferred() {
    DEFERRED.with(|d| d.set(false));
}

/// Push a core command into the buffer.
pub fn push_command(cmd: CoreCommand) {
    COMMANDS.with(|c| c.borrow_mut().push(cmd));
}

/// Take all buffered core commands, leaving the buffer empty.
pub fn take_commands() -> Vec<CoreCommand> {
    COMMANDS.with(|c| {
        let mut commands = c.borrow_mut();
        let mut drained = Vec::with_capacity(commands.len());
        drained.extend(commands.drain(..));
        drained
    })
}

/// Push a domain-specific deferred world mutation that does not belong in
/// [`CoreCommand`]. This is used by crates that cannot depend on
/// `acacia-scripting-ffi`'s domain command enum.
pub fn push_world_command(command: impl FnOnce(&mut acacia_ecs::World) + 'static) {
    WORLD_COMMANDS.with(|c| c.borrow_mut().push(Box::new(command)));
}

/// Take all buffered domain-specific world commands, leaving the buffer empty.
pub fn take_world_commands() -> Vec<WorldCommand> {
    WORLD_COMMANDS.with(|c| {
        let mut commands = c.borrow_mut();
        let mut drained = Vec::with_capacity(commands.len());
        drained.extend(commands.drain(..));
        drained
    })
}

/// Drop all buffered domain-specific world commands without applying them.
pub fn clear_world_commands() {
    WORLD_COMMANDS.with(|c| c.borrow_mut().clear());
}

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

/// Apply a vector of core commands to the world.
pub fn apply_core_commands(world: &mut acacia_ecs::World, commands: Vec<CoreCommand>) {
    for cmd in commands {
        match cmd {
            CoreCommand::Despawn(entity) => {
                world.despawn(entity);
            }
            CoreCommand::SetParent { child, parent } => {
                if world.is_alive(child)
                    && world.is_alive(parent)
                    && crate::node_guard::edge_allowed(world, child, parent)
                {
                    // Defense-in-depth: the FFI setter rejects dimension-edge
                    // violations up front; never wire a violating edge here.
                    world.set_parent(child, parent);
                }
            }
            CoreCommand::RemoveParent(child) => {
                if world.is_alive(child) {
                    world.remove_parent(child);
                }
            }
            CoreCommand::InsertComponentById {
                entity,
                component_id,
                data,
            } => {
                if world.is_alive(entity) {
                    unsafe {
                        let _ = world.add_component_by_id(
                            entity,
                            component_id,
                            data.as_ptr(),
                            data.len(),
                        );
                    }
                }
            }
            CoreCommand::RemoveComponentById {
                entity,
                component_id,
            } => {
                if world.is_alive(entity) {
                    let _ = world.remove_component_by_id(entity, component_id);
                }
            }
            CoreCommand::SetActive { entity, active } => {
                if world.is_alive(entity) {
                    world.set_active(entity, active);
                }
            }
            CoreCommand::SetTransform { entity, transform } => {
                if world.is_alive(entity) {
                    let lt: acacia_ecs::transform3d::LocalTransform3D = transform.into();
                    // Mutate in place when the component already exists so the
                    // change marks the transform dirty (same path as SetPosition).
                    // Replacing via add_component on an existing component sets
                    // neither added_bits nor dirty_bits, so PreRender transform
                    // propagation skips it and the new rotation never reaches the
                    // GlobalTransform3D that frustum culling reads.
                    if let Some(existing) =
                        world.get_component_mut::<acacia_ecs::transform3d::LocalTransform3D>(entity)
                    {
                        *existing = lt;
                    } else if crate::node_guard::transform_insert_allowed(
                        world,
                        entity,
                        crate::node_guard::DIMENSION_3D,
                    ) {
                        // The authoritative caller-facing rejection happens at the
                        // FFI setter; this is defense-in-depth so a stale or
                        // direct-enqueued command never adds a 3D transform to a
                        // general or 2D node.
                        world.add_component(entity, lt);
                    }
                }
            }
            CoreCommand::SetPosition { entity, position } => {
                if world.is_alive(entity) {
                    if let Some(lt) =
                        world.get_component_mut::<acacia_ecs::transform3d::LocalTransform3D>(entity)
                    {
                        lt.position = glam::Vec3::new(position[0], position[1], position[2]);
                    }
                }
            }
            CoreCommand::SetTransform2D { entity, transform } => {
                if world.is_alive(entity) {
                    let lt = acacia_ecs::transform2d::LocalTransform2D {
                        position: Vec2::new(transform.position.x, transform.position.y),
                        rotation: transform.rotation,
                        scale: Vec2::new(transform.scale.x, transform.scale.y),
                    };
                    if let Some(existing) =
                        world.get_component_mut::<acacia_ecs::transform2d::LocalTransform2D>(entity)
                    {
                        *existing = lt;
                    } else if crate::node_guard::transform_insert_allowed(
                        world,
                        entity,
                        crate::node_guard::DIMENSION_2D,
                    ) {
                        // Defense-in-depth: the FFI setter is the authoritative
                        // rejection point; never insert a 2D transform onto a
                        // general or 3D node here.
                        world.add_component(entity, lt);
                    }
                }
            }
            CoreCommand::SetPosition2D { entity, position } => {
                if world.is_alive(entity) {
                    if let Some(lt) =
                        world.get_component_mut::<acacia_ecs::transform2d::LocalTransform2D>(entity)
                    {
                        lt.position = Vec2::new(position[0], position[1]);
                    }
                }
            }
            CoreCommand::SetRotation2D { entity, rotation } => {
                if world.is_alive(entity) {
                    if let Some(lt) =
                        world.get_component_mut::<acacia_ecs::transform2d::LocalTransform2D>(entity)
                    {
                        lt.rotation = rotation;
                    }
                }
            }
            CoreCommand::SetCamera2D { entity, camera } => {
                if world.is_alive(entity) {
                    crate::ffi::camera_2d::write_camera_2d(world, entity, camera);
                }
            }
            CoreCommand::SetName { entity, name } => {
                if world.is_alive(entity) {
                    world.add_component(entity, acacia_ecs::tags::Name(name));
                }
            }
            CoreCommand::AddInstanceById {
                entity,
                component_id,
                data,
            } => {
                if world.is_alive(entity) {
                    unsafe {
                        let _ = world.add_instance_by_id(
                            entity,
                            component_id,
                            data.as_ptr(),
                            data.len(),
                        );
                    }
                }
            }
            CoreCommand::RemoveInstanceById {
                entity,
                component_id,
                extra_index,
            } => {
                if world.is_alive(entity) {
                    world.remove_instance_by_id(entity, component_id, extra_index);
                }
            }
        }
    }
}

/// Flush all buffered core commands.
pub fn flush_core_commands(world: &mut acacia_ecs::World) {
    let commands = take_commands();
    apply_core_commands(world, commands);
}

/// Flush all buffered domain-specific world commands.
pub fn flush_world_commands(world: &mut acacia_ecs::World) {
    for command in take_world_commands() {
        command(world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::transform3d::LocalTransform3D;
    use acacia_ecs::World;

    fn setup() -> World {
        exit_deferred();
        let _ = take_commands();
        let mut world = World::new();
        world.register_component::<acacia_ecs::hierarchy::Parent>("Parent");
        world.register_component::<acacia_ecs::hierarchy::Children>("Children");
        world.register_component::<acacia_ecs::disable::Disabled>("Disabled");
        world.register_component::<acacia_ecs::disable::DisabledByParent>("DisabledByParent");
        world
    }

    #[test]
    fn deferred_mode_default_off() {
        exit_deferred();
        assert!(!is_deferred());
    }

    #[test]
    fn enter_exit_deferred() {
        exit_deferred();
        enter_deferred();
        assert!(is_deferred());
        exit_deferred();
        assert!(!is_deferred());
    }

    #[test]
    fn push_and_take_commands() {
        let _ = take_commands();
        let entity = Entity::new(0, 1);
        push_command(CoreCommand::Despawn(entity));
        push_command(CoreCommand::SetActive {
            entity,
            active: false,
        });
        let cmds = take_commands();
        assert_eq!(cmds.len(), 2);
        assert!(take_commands().is_empty());
    }

    #[test]
    fn taking_commands_preserves_queue_capacity() {
        let _ = take_commands();
        COMMANDS.with(|c| c.borrow_mut().reserve(8));
        let capacity = COMMANDS.with(|c| c.borrow().capacity());

        push_command(CoreCommand::Despawn(Entity::new(0, 1)));
        let commands = take_commands();

        assert_eq!(commands.len(), 1);
        COMMANDS.with(|c| {
            let commands = c.borrow();
            assert!(commands.is_empty());
            assert_eq!(commands.capacity(), capacity);
        });
    }

    #[test]
    fn taking_world_commands_preserves_queue_capacity() {
        let _ = take_world_commands();
        WORLD_COMMANDS.with(|c| c.borrow_mut().reserve(8));
        let capacity = WORLD_COMMANDS.with(|c| c.borrow().capacity());

        push_world_command(|_| {});
        let commands = take_world_commands();

        assert_eq!(commands.len(), 1);
        WORLD_COMMANDS.with(|c| {
            let commands = c.borrow();
            assert!(commands.is_empty());
            assert_eq!(commands.capacity(), capacity);
        });
    }

    #[test]
    fn flush_despawn_defers_until_flush() {
        let mut world = setup();
        let entity = world.spawn();
        assert!(world.is_alive(entity));

        push_command(CoreCommand::Despawn(entity));
        assert!(
            world.is_alive(entity),
            "entity must still be alive before flush"
        );

        flush_core_commands(&mut world);
        assert!(!world.is_alive(entity), "entity must be dead after flush");
    }

    #[test]
    fn flush_set_parent() {
        let mut world = setup();
        let parent = world.spawn();
        let child = world.spawn();

        push_command(CoreCommand::SetParent { child, parent });
        flush_core_commands(&mut world);

        let p = world.get_component::<acacia_ecs::hierarchy::Parent>(child);
        assert!(p.is_some());
        assert_eq!(p.unwrap().0, parent);
    }

    #[test]
    fn flush_remove_parent() {
        let mut world = setup();
        let parent = world.spawn();
        let child = world.spawn();
        world.set_parent(child, parent);

        push_command(CoreCommand::RemoveParent(child));
        flush_core_commands(&mut world);

        let p = world.get_component::<acacia_ecs::hierarchy::Parent>(child);
        assert!(p.is_none());
    }

    #[test]
    fn flush_set_active() {
        let mut world = setup();
        let entity = world.spawn();

        push_command(CoreCommand::SetActive {
            entity,
            active: false,
        });
        flush_core_commands(&mut world);

        let disabled = world
            .get_component::<acacia_ecs::disable::Disabled>(entity)
            .is_some();
        assert!(disabled, "entity must be disabled after flush");
    }

    #[test]
    fn flush_skips_dead_entities() {
        let mut world = setup();
        let entity = world.spawn();
        world.despawn(entity);

        push_command(CoreCommand::SetActive {
            entity,
            active: false,
        });
        flush_core_commands(&mut world);
    }

    #[test]
    fn flush_preserves_command_order() {
        let mut world = setup();
        let parent = world.spawn();
        let child = world.spawn();

        push_command(CoreCommand::SetParent { child, parent });
        push_command(CoreCommand::Despawn(parent));

        flush_core_commands(&mut world);

        assert!(!world.is_alive(parent));
        let p = world.get_component::<acacia_ecs::hierarchy::Parent>(child);
        assert!(p.is_some(), "set_parent must have run before despawn");
    }

    #[test]
    fn flush_insert_component_by_id() {
        let mut world = setup();
        let entity = world.spawn();

        let comp_id = ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            comp_id,
            std::alloc::Layout::new::<[u8; 4]>(),
            None,
            None,
            "TestComp",
        );

        let data = vec![1u8, 2, 3, 4];
        push_command(CoreCommand::InsertComponentById {
            entity,
            component_id: comp_id,
            data,
        });

        assert!(
            !world.has_component_by_id(entity, comp_id),
            "component must not exist before flush"
        );

        flush_core_commands(&mut world);

        assert!(
            world.has_component_by_id(entity, comp_id),
            "component must exist after flush"
        );
    }

    #[test]
    fn flush_remove_component_by_id() {
        let mut world = setup();
        let entity = world.spawn();

        let comp_id = ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            comp_id,
            std::alloc::Layout::new::<[u8; 4]>(),
            None,
            None,
            "TestComp",
        );
        let data = [0u8; 4];
        unsafe {
            let _ = world.add_component_by_id(entity, comp_id, data.as_ptr(), 4);
        }

        push_command(CoreCommand::RemoveComponentById {
            entity,
            component_id: comp_id,
        });

        flush_core_commands(&mut world);

        assert!(
            !world.has_component_by_id(entity, comp_id),
            "component must be removed after flush"
        );
    }

    #[test]
    fn flush_set_transform() {
        let mut world = setup();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        let entity = world.spawn();

        let transform = FfiTransform3D {
            position: crate::types::FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            rotation: crate::types::FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: crate::types::FfiVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        };
        push_command(CoreCommand::SetTransform { entity, transform });
        flush_core_commands(&mut world);

        let lt = world.get_component::<LocalTransform3D>(entity);
        assert!(lt.is_some(), "LocalTransform3D must exist after flush");
        let lt = lt.unwrap();
        assert_eq!(lt.position, glam::Vec3::new(1.0, 2.0, 3.0));
    }

    // A test-local marker mirroring NodeDimension's wire codes, read back by an
    // installed dimension-lookup hook (avoids a dependency cycle on acacia-node).
    #[derive(Clone, Copy)]
    struct TestDim(u8);
    impl acacia_ecs::Component for TestDim {
        fn name() -> &'static str {
            "TestDimFlush"
        }
    }

    fn install_flush_dim_lookup() {
        crate::node_guard::install_dimension_lookup(|world, entity| {
            if !world.is_alive(entity) {
                return None;
            }
            world.get_component::<TestDim>(entity).map(|d| d.0)
        });
    }

    fn identity_ffi_transform_3d() -> FfiTransform3D {
        FfiTransform3D {
            position: crate::types::FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            rotation: crate::types::FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: crate::types::FfiVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        }
    }

    /// Defense-in-depth: a SetTransform command targeting a general-marked
    /// entity inserts no transform at flush.
    #[test]
    fn flush_set_transform_on_general_node_inserts_nothing() {
        install_flush_dim_lookup();
        let mut world = setup();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<TestDim>("TestDimFlush");
        let entity = world.spawn();
        world.add_component(entity, TestDim(crate::node_guard::DIMENSION_GENERAL));

        push_command(CoreCommand::SetTransform {
            entity,
            transform: identity_ffi_transform_3d(),
        });
        flush_core_commands(&mut world);

        assert!(
            world.get_component::<LocalTransform3D>(entity).is_none(),
            "general node must not receive a transform at flush"
        );
    }

    /// A SetTransform command targeting a 3D-marked entity still inserts.
    #[test]
    fn flush_set_transform_on_3d_node_inserts() {
        install_flush_dim_lookup();
        let mut world = setup();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<TestDim>("TestDimFlush");
        let entity = world.spawn();
        world.add_component(entity, TestDim(crate::node_guard::DIMENSION_3D));

        push_command(CoreCommand::SetTransform {
            entity,
            transform: identity_ffi_transform_3d(),
        });
        flush_core_commands(&mut world);

        assert!(world.get_component::<LocalTransform3D>(entity).is_some());
    }

    /// Defense-in-depth: a SetParent command wiring a dimension-violating edge
    /// is dropped at flush -- no parent edge is created.
    #[test]
    fn flush_set_parent_rejects_mismatched_edge() {
        install_flush_dim_lookup();
        let mut world = setup();
        world.register_component::<TestDim>("TestDimFlush");
        let parent = world.spawn();
        world.add_component(parent, TestDim(crate::node_guard::DIMENSION_2D));
        let child = world.spawn();
        world.add_component(child, TestDim(crate::node_guard::DIMENSION_3D));

        push_command(CoreCommand::SetParent { child, parent });
        flush_core_commands(&mut world);

        assert!(
            world
                .get_component::<acacia_ecs::hierarchy::Parent>(child)
                .is_none(),
            "a dimension-violating edge must not be wired at flush"
        );
    }

    #[test]
    fn flush_set_position() {
        let mut world = setup();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        let entity = world.spawn();

        let original = LocalTransform3D {
            position: glam::Vec3::ZERO,
            rotation: glam::Quat::from_rotation_y(1.0),
            scale: glam::Vec3::new(2.0, 2.0, 2.0),
        };
        world.add_component(entity, original);

        push_command(CoreCommand::SetPosition {
            entity,
            position: [5.0, 6.0, 7.0],
        });
        flush_core_commands(&mut world);

        let lt = world.get_component::<LocalTransform3D>(entity).unwrap();
        assert_eq!(lt.position, glam::Vec3::new(5.0, 6.0, 7.0));
        assert_eq!(
            lt.scale,
            glam::Vec3::new(2.0, 2.0, 2.0),
            "scale must be unchanged"
        );
    }

    fn sample_transform_2d(x: f32, y: f32) -> FfiTransform2D {
        FfiTransform2D {
            position: crate::types::FfiVec2 { x, y },
            rotation: 0.25,
            scale: crate::types::FfiVec2 { x: 3.0, y: 4.0 },
        }
    }

    #[test]
    fn flush_set_transform_2d() {
        let mut world = setup();
        world.register_component::<acacia_ecs::transform2d::LocalTransform2D>("LocalTransform2D");
        let entity = world.spawn();

        push_command(CoreCommand::SetTransform2D {
            entity,
            transform: sample_transform_2d(1.0, 2.0),
        });
        flush_core_commands(&mut world);

        let lt = world.get_component::<acacia_ecs::transform2d::LocalTransform2D>(entity);
        assert!(lt.is_some(), "LocalTransform2D must exist after flush");
        let lt = lt.unwrap();
        assert_eq!(lt.position, Vec2::new(1.0, 2.0));
        assert_eq!(lt.rotation, 0.25);
        assert_eq!(lt.scale, Vec2::new(3.0, 4.0));
    }

    #[test]
    fn flush_set_position_2d_preserves_other_fields() {
        let mut world = setup();
        world.register_component::<acacia_ecs::transform2d::LocalTransform2D>("LocalTransform2D");
        let entity = world.spawn();
        world.add_component(
            entity,
            acacia_ecs::transform2d::LocalTransform2D {
                position: Vec2::ZERO,
                rotation: 1.0,
                scale: Vec2::new(2.0, 2.0),
            },
        );

        push_command(CoreCommand::SetPosition2D {
            entity,
            position: [5.0, 6.0],
        });
        flush_core_commands(&mut world);

        let lt = world
            .get_component::<acacia_ecs::transform2d::LocalTransform2D>(entity)
            .unwrap();
        assert_eq!(lt.position, Vec2::new(5.0, 6.0));
        assert_eq!(lt.rotation, 1.0, "rotation must be unchanged");
        assert_eq!(lt.scale, Vec2::new(2.0, 2.0), "scale must be unchanged");
    }

    #[test]
    fn flush_set_rotation_2d_preserves_other_fields() {
        let mut world = setup();
        world.register_component::<acacia_ecs::transform2d::LocalTransform2D>("LocalTransform2D");
        let entity = world.spawn();
        world.add_component(
            entity,
            acacia_ecs::transform2d::LocalTransform2D {
                position: Vec2::new(1.0, 2.0),
                rotation: 0.0,
                scale: Vec2::new(2.0, 2.0),
            },
        );

        push_command(CoreCommand::SetRotation2D {
            entity,
            rotation: 1.5,
        });
        flush_core_commands(&mut world);

        let lt = world
            .get_component::<acacia_ecs::transform2d::LocalTransform2D>(entity)
            .unwrap();
        assert_eq!(lt.rotation, 1.5);
        assert_eq!(
            lt.position,
            Vec2::new(1.0, 2.0),
            "position must be unchanged"
        );
        assert_eq!(lt.scale, Vec2::new(2.0, 2.0), "scale must be unchanged");
    }

    #[test]
    fn overlay_records_position_2d_field_only() {
        begin_script_overlay();
        let entity = Entity::new(20, 1);
        overlay_record_position_2d(entity, Vec2::new(1.0, 2.0));

        let pending = overlay_get_2d(entity).expect("entity must have a pending entry");
        assert_eq!(pending.position, Some(Vec2::new(1.0, 2.0)));
        assert_eq!(pending.rotation, None, "rotation must stay unset");
        assert_eq!(pending.scale, None, "scale must stay unset");
        end_script_overlay();
    }

    #[test]
    fn overlay_records_rotation_2d_field_only() {
        begin_script_overlay();
        let entity = Entity::new(21, 1);
        overlay_record_rotation_2d(entity, 0.5);

        let pending = overlay_get_2d(entity).expect("entity must have a pending entry");
        assert_eq!(pending.rotation, Some(0.5));
        assert_eq!(pending.position, None, "position must stay unset");
        assert_eq!(pending.scale, None, "scale must stay unset");
        end_script_overlay();
    }

    #[test]
    fn overlay_records_transform_2d_all_fields() {
        begin_script_overlay();
        let entity = Entity::new(22, 1);
        overlay_record_transform_2d(entity, sample_transform_2d(1.0, 2.0));

        let pending = overlay_get_2d(entity).expect("entity must have a pending entry");
        assert_eq!(pending.position, Some(Vec2::new(1.0, 2.0)));
        assert_eq!(pending.rotation, Some(0.25));
        assert_eq!(pending.scale, Some(Vec2::new(3.0, 4.0)));
        end_script_overlay();
    }

    #[test]
    fn overlay_2d_begin_end_clears_pending() {
        let entity = Entity::new(23, 1);

        begin_script_overlay();
        overlay_record_position_2d(entity, Vec2::new(1.0, 1.0));
        assert!(overlay_get_2d(entity).is_some());
        end_script_overlay();

        assert!(
            overlay_get_2d(entity).is_none(),
            "end_script_overlay must clear pending 2D writes"
        );

        // A fresh begin must also start empty even without an intervening end.
        begin_script_overlay();
        overlay_record_position_2d(entity, Vec2::new(2.0, 2.0));
        begin_script_overlay();
        assert!(
            overlay_get_2d(entity).is_none(),
            "begin_script_overlay must clear any prior pending 2D writes"
        );
        end_script_overlay();
    }

    #[test]
    fn overlay_2d_isolates_entities() {
        begin_script_overlay();
        let a = Entity::new(24, 1);
        let b = Entity::new(25, 1);
        overlay_record_position_2d(a, Vec2::new(9.0, 0.0));

        assert_eq!(
            overlay_get_2d(a).unwrap().position,
            Some(Vec2::new(9.0, 0.0))
        );
        assert!(
            overlay_get_2d(b).is_none(),
            "writing entity A must not create a pending entry for B"
        );
        end_script_overlay();
    }

    #[test]
    fn overlay_records_position_field_only() {
        begin_script_overlay();
        let entity = Entity::new(3, 1);
        overlay_record_position(entity, Vec3::new(1.0, 2.0, 3.0));

        let pending = overlay_get(entity).expect("entity must have a pending entry");
        assert_eq!(pending.position, Some(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(pending.rotation, None, "rotation must stay unset");
        assert_eq!(pending.scale, None, "scale must stay unset");
        end_script_overlay();
    }

    #[test]
    fn overlay_records_transform_all_fields() {
        begin_script_overlay();
        let entity = Entity::new(4, 1);
        let t = FfiTransform3D {
            position: crate::types::FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            rotation: crate::types::FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: crate::types::FfiVec3 {
                x: 5.0,
                y: 6.0,
                z: 7.0,
            },
        };
        overlay_record_transform(entity, t);

        let pending = overlay_get(entity).expect("entity must have a pending entry");
        assert_eq!(pending.position, Some(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(pending.rotation, Some(Quat::from_xyzw(0.0, 0.0, 0.0, 1.0)));
        assert_eq!(pending.scale, Some(Vec3::new(5.0, 6.0, 7.0)));
        end_script_overlay();
    }

    #[test]
    fn overlay_begin_end_clears_pending() {
        let entity = Entity::new(5, 1);

        begin_script_overlay();
        overlay_record_position(entity, Vec3::new(1.0, 1.0, 1.0));
        assert!(overlay_get(entity).is_some());
        end_script_overlay();

        assert!(
            overlay_get(entity).is_none(),
            "end_script_overlay must clear pending writes"
        );

        // A fresh begin must also start empty even without an intervening end.
        begin_script_overlay();
        assert!(
            overlay_get(entity).is_none(),
            "begin_script_overlay must clear any prior pending writes"
        );
        end_script_overlay();
    }

    #[test]
    fn overlay_isolates_entities() {
        begin_script_overlay();
        let a = Entity::new(6, 1);
        let b = Entity::new(7, 1);
        overlay_record_position(a, Vec3::new(9.0, 0.0, 0.0));

        assert_eq!(
            overlay_get(a).unwrap().position,
            Some(Vec3::new(9.0, 0.0, 0.0))
        );
        assert!(
            overlay_get(b).is_none(),
            "writing entity A must not create a pending entry for B"
        );
        end_script_overlay();
    }

    fn sample_rigidbody(gravity_scale: f32) -> FfiRigidbody3D {
        FfiRigidbody3D {
            gravity_scale,
            linear_damping: 0.0,
            angular_damping: 0.0,
            mass_override: 0.0,
            freeze_rotation: crate::types::FfiBVec3 { x: 0, y: 0, z: 0 },
            freeze_position: crate::types::FfiBVec3 { x: 0, y: 0, z: 0 },
            body_type: crate::types::FfiBodyType::DYNAMIC,
            ccd_enabled: 0,
            has_mass_override: 0,
        }
    }

    #[test]
    fn overlay_camera_record_get_round_trips() {
        begin_script_overlay();
        let entity = Entity::new(10, 1);
        let cam = PendingCamera3D {
            fov: 1.25,
            priority: 7,
            ..Default::default()
        };
        overlay_record_camera(entity, cam);

        assert_eq!(overlay_get_camera(entity), Some(cam));
        end_script_overlay();
    }

    #[test]
    fn overlay_rigidbody_record_get_round_trips() {
        begin_script_overlay();
        let entity = Entity::new(11, 1);
        let rb = sample_rigidbody(3.5);
        overlay_record_rigidbody(entity, rb);

        assert_eq!(overlay_get_rigidbody(entity), Some(rb));
        end_script_overlay();
    }

    fn sample_light(intensity: f32) -> FfiLight {
        FfiLight {
            light_type: crate::types::FfiLightType::POINT,
            color_r: 0.5,
            color_g: 0.6,
            color_b: 0.7,
            intensity,
            range: 10.0,
            inner_angle: 0.1,
            outer_angle: 0.2,
            enabled: 1,
        }
    }

    #[test]
    fn overlay_light_record_get_round_trips() {
        begin_script_overlay();
        let entity = Entity::new(30, 1);
        assert!(overlay_get_light(entity).is_none());
        let light = sample_light(2.0);
        overlay_record_light(entity, light);

        assert_eq!(overlay_get_light(entity), Some(light));
        end_script_overlay();
    }

    #[test]
    fn overlay_light_begin_end_clears_and_isolates() {
        let a = Entity::new(31, 1);
        let b = Entity::new(32, 1);

        begin_script_overlay();
        overlay_record_light(a, sample_light(1.0));
        assert!(overlay_get_light(a).is_some());
        assert!(
            overlay_get_light(b).is_none(),
            "writing light for A must not create a pending entry for B"
        );
        end_script_overlay();

        assert!(
            overlay_get_light(a).is_none(),
            "end_script_overlay must clear pending light writes"
        );

        // A fresh begin must also start empty even without an intervening end.
        begin_script_overlay();
        overlay_record_light(a, sample_light(2.0));
        begin_script_overlay();
        assert!(
            overlay_get_light(a).is_none(),
            "begin_script_overlay must clear any prior pending light writes"
        );
        end_script_overlay();
    }

    fn sample_light2d(intensity: f32) -> FfiLight2D {
        FfiLight2D {
            light_type: crate::types::FfiLight2DType::POINT,
            color_r: 0.1,
            color_g: 0.2,
            color_b: 0.3,
            intensity,
            radius: 5.0,
            falloff: 1.5,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: 1,
        }
    }

    #[test]
    fn overlay_light2d_record_get_round_trips() {
        begin_script_overlay();
        let entity = Entity::new(33, 1);
        assert!(overlay_get_light2d(entity).is_none());
        let light = sample_light2d(3.0);
        overlay_record_light2d(entity, light);

        assert_eq!(overlay_get_light2d(entity), Some(light));
        end_script_overlay();
    }

    #[test]
    fn overlay_light2d_begin_end_clears_and_isolates() {
        let a = Entity::new(34, 1);
        let b = Entity::new(35, 1);

        begin_script_overlay();
        overlay_record_light2d(a, sample_light2d(1.0));
        assert!(overlay_get_light2d(a).is_some());
        assert!(
            overlay_get_light2d(b).is_none(),
            "writing 2D light for A must not create a pending entry for B"
        );
        end_script_overlay();

        assert!(
            overlay_get_light2d(a).is_none(),
            "end_script_overlay must clear pending 2D light writes"
        );

        begin_script_overlay();
        overlay_record_light2d(a, sample_light2d(2.0));
        begin_script_overlay();
        assert!(
            overlay_get_light2d(a).is_none(),
            "begin_script_overlay must clear any prior pending 2D light writes"
        );
        end_script_overlay();
    }

    #[test]
    fn overlay_shadow_caster2d_record_get_round_trips() {
        begin_script_overlay();
        let entity = Entity::new(36, 1);
        assert!(overlay_get_shadow_caster2d(entity).is_none());
        let shape = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.5, 1.0),
        ];
        overlay_record_shadow_caster2d(entity, shape.clone());

        assert_eq!(overlay_get_shadow_caster2d(entity), Some(shape));
        end_script_overlay();
    }

    #[test]
    fn overlay_shadow_caster2d_begin_end_clears_and_isolates() {
        let a = Entity::new(37, 1);
        let b = Entity::new(38, 1);

        begin_script_overlay();
        overlay_record_shadow_caster2d(a, vec![Vec2::ONE]);
        assert!(overlay_get_shadow_caster2d(a).is_some());
        assert!(
            overlay_get_shadow_caster2d(b).is_none(),
            "writing a shadow caster for A must not create a pending entry for B"
        );
        end_script_overlay();

        assert!(
            overlay_get_shadow_caster2d(a).is_none(),
            "end_script_overlay must clear pending shadow caster writes"
        );

        begin_script_overlay();
        overlay_record_shadow_caster2d(a, vec![Vec2::ZERO]);
        begin_script_overlay();
        assert!(
            overlay_get_shadow_caster2d(a).is_none(),
            "begin_script_overlay must clear any prior pending shadow caster writes"
        );
        end_script_overlay();
    }

    fn sample_rigidbody_2d(gravity_scale: f32) -> PendingRigidbody2D {
        PendingRigidbody2D {
            gravity_scale,
            ..Default::default()
        }
    }

    #[test]
    fn overlay_rigidbody_2d_record_get_round_trips() {
        begin_script_overlay();
        let entity = Entity::new(15, 1);
        let rb = sample_rigidbody_2d(4.25);
        overlay_record_rigidbody_2d(entity, rb);

        assert_eq!(overlay_get_rigidbody_2d(entity), Some(rb));
        end_script_overlay();
    }

    #[test]
    fn overlay_2d_rigidbody_begin_end_clears_and_isolates() {
        let a = Entity::new(16, 1);
        let b = Entity::new(17, 1);

        begin_script_overlay();
        overlay_record_rigidbody_2d(a, sample_rigidbody_2d(1.0));
        assert!(overlay_get_rigidbody_2d(a).is_some());
        assert!(
            overlay_get_rigidbody_2d(b).is_none(),
            "writing rigidbody for A must not create a pending entry for B"
        );
        end_script_overlay();

        assert!(
            overlay_get_rigidbody_2d(a).is_none(),
            "end_script_overlay must clear pending 2D rigidbody writes"
        );

        // A fresh begin must also start empty even without an intervening end.
        begin_script_overlay();
        overlay_record_rigidbody_2d(a, sample_rigidbody_2d(2.0));
        begin_script_overlay();
        assert!(
            overlay_get_rigidbody_2d(a).is_none(),
            "begin_script_overlay must clear any prior pending 2D rigidbody writes"
        );
        end_script_overlay();
    }

    fn sample_camera_2d(zoom: f32) -> PendingCamera2D {
        PendingCamera2D {
            zoom,
            viewport_width: 1.0,
            viewport_height: 1.0,
            culling_mask: u32::MAX,
            enabled: 1,
            clear_mode: 1,
            ..Default::default()
        }
    }

    #[test]
    fn overlay_camera_2d_record_get_round_trips() {
        begin_script_overlay();
        let entity = Entity::new(18, 1);
        let cam = sample_camera_2d(5.5);
        overlay_record_camera_2d(entity, cam);

        assert_eq!(overlay_get_camera_2d(entity), Some(cam));
        end_script_overlay();
    }

    #[test]
    fn overlay_2d_camera_begin_end_clears_and_isolates() {
        let a = Entity::new(19, 1);
        let b = Entity::new(26, 1);

        begin_script_overlay();
        overlay_record_camera_2d(a, sample_camera_2d(1.0));
        assert!(overlay_get_camera_2d(a).is_some());
        assert!(
            overlay_get_camera_2d(b).is_none(),
            "writing camera for A must not create a pending entry for B"
        );
        end_script_overlay();

        assert!(
            overlay_get_camera_2d(a).is_none(),
            "end_script_overlay must clear pending 2D camera writes"
        );

        // A fresh begin must also start empty even without an intervening end.
        begin_script_overlay();
        overlay_record_camera_2d(a, sample_camera_2d(2.0));
        begin_script_overlay();
        assert!(
            overlay_get_camera_2d(a).is_none(),
            "begin_script_overlay must clear any prior pending 2D camera writes"
        );
        end_script_overlay();
    }

    #[test]
    fn overlay_begin_end_clears_camera_and_rigidbody() {
        let entity = Entity::new(12, 1);

        begin_script_overlay();
        overlay_record_camera(entity, PendingCamera3D::default());
        overlay_record_rigidbody(entity, sample_rigidbody(1.0));
        assert!(overlay_get_camera(entity).is_some());
        assert!(overlay_get_rigidbody(entity).is_some());
        end_script_overlay();

        assert!(
            overlay_get_camera(entity).is_none(),
            "end_script_overlay must clear pending camera writes"
        );
        assert!(
            overlay_get_rigidbody(entity).is_none(),
            "end_script_overlay must clear pending rigidbody writes"
        );

        // A fresh begin must also start empty even without an intervening end.
        begin_script_overlay();
        overlay_record_camera(entity, PendingCamera3D::default());
        overlay_record_rigidbody(entity, sample_rigidbody(1.0));
        begin_script_overlay();
        assert!(
            overlay_get_camera(entity).is_none(),
            "begin_script_overlay must clear any prior pending camera writes"
        );
        assert!(
            overlay_get_rigidbody(entity).is_none(),
            "begin_script_overlay must clear any prior pending rigidbody writes"
        );
        end_script_overlay();
    }

    #[test]
    fn overlay_camera_and_rigidbody_isolate_entities() {
        begin_script_overlay();
        let a = Entity::new(13, 1);
        let b = Entity::new(14, 1);
        overlay_record_camera(a, PendingCamera3D::default());
        overlay_record_rigidbody(a, sample_rigidbody(2.0));

        assert!(overlay_get_camera(a).is_some());
        assert!(overlay_get_rigidbody(a).is_some());
        assert!(
            overlay_get_camera(b).is_none(),
            "writing camera for A must not create a pending entry for B"
        );
        assert!(
            overlay_get_rigidbody(b).is_none(),
            "writing rigidbody for A must not create a pending entry for B"
        );
        end_script_overlay();
    }

    #[test]
    fn flush_set_name() {
        let mut world = setup();
        world.register_component::<acacia_ecs::tags::Name>("Name");
        let entity = world.spawn();

        push_command(CoreCommand::SetName {
            entity,
            name: "Player".to_string(),
        });
        flush_core_commands(&mut world);

        let name = world.get_component::<acacia_ecs::tags::Name>(entity);
        assert!(name.is_some(), "Name must exist after flush");
        assert_eq!(name.unwrap().0, "Player");
    }
}
