use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::{PendingBillboardRenderer, PendingDecal};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_render::{
    BillboardRenderer, Decal, DecalChannels, MaterialId, MeshFilter, MeshRenderer,
};

/// FFI-safe mesh filter component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiMeshFilter {
    pub mesh: [u8; 16],
}

impl From<MeshFilter> for FfiMeshFilter {
    fn from(filter: MeshFilter) -> Self {
        FfiMeshFilter {
            mesh: *filter.mesh.id().uuid().as_bytes(),
        }
    }
}

impl From<FfiMeshFilter> for MeshFilter {
    fn from(ffi: FfiMeshFilter) -> Self {
        MeshFilter {
            mesh: Handle::<Mesh>::new(AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.mesh))),
            lod_meshes: Vec::new(),
        }
    }
}

pub(crate) fn write_mesh_filter(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiMeshFilter,
) {
    world.add_component(entity, MeshFilter::from(*data));
}

/// FFI-safe mesh renderer component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiMeshRenderer {
    pub material: [u8; 16],
    pub sort_order: u16,
    pub enabled: u8,
    pub sort_layer: u8,
    pub casts_shadows: u8,
}

impl From<MeshRenderer> for FfiMeshRenderer {
    fn from(mr: MeshRenderer) -> Self {
        FfiMeshRenderer {
            material: *mr.material.0.uuid().as_bytes(),
            sort_order: mr.sort_order,
            enabled: if mr.enabled { 1 } else { 0 },
            sort_layer: mr.sort_layer,
            casts_shadows: if mr.casts_shadows { 1 } else { 0 },
        }
    }
}

impl From<FfiMeshRenderer> for MeshRenderer {
    fn from(ffi: FfiMeshRenderer) -> Self {
        MeshRenderer {
            material: MaterialId(AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.material))),
            sort_order: ffi.sort_order,
            enabled: ffi.enabled != 0,
            sort_layer: ffi.sort_layer,
            casts_shadows: ffi.casts_shadows != 0,
        }
    }
}

pub(crate) fn write_mesh_renderer(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiMeshRenderer,
) {
    world.add_component(entity, MeshRenderer::from(*data));
}

fn require_bool_byte(value: u8, name: &str) -> Result<(), StatusCode> {
    if value <= 1 {
        Ok(())
    } else {
        set_last_error(&format!("{name} must be 0 or 1"));
        Err(StatusCode::InvalidArgument)
    }
}

fn validate_mesh_renderer(data: &FfiMeshRenderer) -> Result<(), StatusCode> {
    require_bool_byte(data.enabled, "enabled")?;
    require_bool_byte(data.casts_shadows, "casts_shadows")?;
    Ok(())
}

fn ffi_from_pending_mesh_renderer(
    pending: acacia_scripting_core::script_commands::PendingMeshRenderer,
    base: Option<FfiMeshRenderer>,
) -> Option<FfiMeshRenderer> {
    let mut out = match base {
        Some(base) => base,
        None => FfiMeshRenderer {
            material: pending.material?,
            sort_order: pending.sort_order?,
            enabled: pending.enabled?,
            sort_layer: pending.sort_layer?,
            casts_shadows: pending.casts_shadows?,
        },
    };
    if let Some(material) = pending.material {
        out.material = material;
    }
    if let Some(sort_order) = pending.sort_order {
        out.sort_order = sort_order;
    }
    if let Some(enabled) = pending.enabled {
        out.enabled = enabled;
    }
    if let Some(sort_layer) = pending.sort_layer {
        out.sort_layer = sort_layer;
    }
    if let Some(casts_shadows) = pending.casts_shadows {
        out.casts_shadows = casts_shadows;
    }
    Some(out)
}

/// FFI-safe decal component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiDecal {
    pub material: [u8; 16],
    pub priority: i32,
    pub layer_mask: u32,
    pub channels: u8,
    pub enabled: u8,
}

impl From<Decal> for FfiDecal {
    fn from(decal: Decal) -> Self {
        FfiDecal {
            material: *decal.material.uuid().as_bytes(),
            enabled: if decal.enabled { 1 } else { 0 },
            priority: decal.priority,
            layer_mask: decal.layer_mask,
            channels: decal.channels.bits(),
        }
    }
}

impl From<FfiDecal> for Decal {
    fn from(ffi: FfiDecal) -> Self {
        Decal {
            material: AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.material)),
            enabled: ffi.enabled != 0,
            priority: ffi.priority,
            layer_mask: ffi.layer_mask,
            channels: DecalChannels::from_bits(ffi.channels),
        }
    }
}

fn validate_decal(data: &FfiDecal) -> Result<(), StatusCode> {
    require_bool_byte(data.enabled, "enabled")?;
    if data.channels & !DecalChannels::ALL.bits() != 0 {
        set_last_error("channels contains unsupported DecalChannels bits");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(crate) fn write_decal(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiDecal,
) {
    world.add_component(entity, Decal::from(*data));
}

fn pending_decal_from_ffi(ffi: &FfiDecal) -> PendingDecal {
    PendingDecal {
        material: ffi.material,
        enabled: ffi.enabled,
        priority: ffi.priority,
        layer_mask: ffi.layer_mask,
        channels: ffi.channels,
    }
}

fn ffi_from_pending_decal(pending: &PendingDecal) -> FfiDecal {
    FfiDecal {
        material: pending.material,
        enabled: pending.enabled,
        priority: pending.priority,
        layer_mask: pending.layer_mask,
        channels: pending.channels,
    }
}

/// FFI-safe billboard renderer component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiBillboardRenderer {
    pub material: [u8; 16],
    pub size_x: f32,
    pub size_y: f32,
    pub sort_order: u16,
    pub enabled: u8,
    pub sort_layer: u8,
}

impl From<BillboardRenderer> for FfiBillboardRenderer {
    fn from(renderer: BillboardRenderer) -> Self {
        FfiBillboardRenderer {
            material: *renderer.material.0.uuid().as_bytes(),
            size_x: renderer.size.x,
            size_y: renderer.size.y,
            sort_order: renderer.sort_order,
            enabled: if renderer.enabled { 1 } else { 0 },
            sort_layer: renderer.sort_layer,
        }
    }
}

impl From<FfiBillboardRenderer> for BillboardRenderer {
    fn from(ffi: FfiBillboardRenderer) -> Self {
        BillboardRenderer {
            material: MaterialId(AssetId::from_uuid(uuid::Uuid::from_bytes(ffi.material))),
            enabled: ffi.enabled != 0,
            size: glam::Vec2::new(ffi.size_x, ffi.size_y),
            sort_layer: ffi.sort_layer,
            sort_order: ffi.sort_order,
        }
    }
}

fn validate_billboard_renderer(data: &FfiBillboardRenderer) -> Result<(), StatusCode> {
    require_bool_byte(data.enabled, "enabled")?;
    if !data.size_x.is_finite() || data.size_x < 0.0 {
        set_last_error("size_x must be finite and non-negative");
        return Err(StatusCode::InvalidArgument);
    }
    if !data.size_y.is_finite() || data.size_y < 0.0 {
        set_last_error("size_y must be finite and non-negative");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

pub(crate) fn write_billboard_renderer(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiBillboardRenderer,
) {
    world.add_component(entity, BillboardRenderer::from(*data));
}

fn pending_billboard_renderer_from_ffi(ffi: &FfiBillboardRenderer) -> PendingBillboardRenderer {
    PendingBillboardRenderer {
        material: ffi.material,
        size_x: ffi.size_x,
        size_y: ffi.size_y,
        sort_order: ffi.sort_order,
        enabled: ffi.enabled,
        sort_layer: ffi.sort_layer,
    }
}

fn ffi_from_pending_billboard_renderer(pending: &PendingBillboardRenderer) -> FfiBillboardRenderer {
    FfiBillboardRenderer {
        material: pending.material,
        size_x: pending.size_x,
        size_y: pending.size_y,
        sort_order: pending.sort_order,
        enabled: pending.enabled,
        sort_layer: pending.sort_layer,
    }
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiMeshRenderer`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_mesh_renderer_get(
    entity: FfiEntity,
    out: *mut FfiMeshRenderer,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let live = world
            .get_component::<MeshRenderer>(e)
            .cloned()
            .map(FfiMeshRenderer::from);
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(pending) =
                acacia_scripting_core::script_commands::overlay_get_mesh_renderer(e)
            {
                if let Some(renderer) = ffi_from_pending_mesh_renderer(pending, live) {
                    unsafe { *out = renderer };
                    return StatusCode::Ok;
                }
                set_last_error("entity has no MeshRenderer");
                return StatusCode::ComponentNotFound;
            }
        }
        match live {
            Some(mr) => {
                unsafe { *out = mr };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no MeshRenderer");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `data` must point to a valid, readable `FfiMeshRenderer`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_mesh_renderer_set(
    entity: FfiEntity,
    data: *const FfiMeshRenderer,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_mr = unsafe { *data };
    if let Err(status) = validate_mesh_renderer(&ffi_mr) {
        return status;
    }

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            acacia_scripting_core::script_commands::overlay_record_mesh_renderer(
                e,
                ffi_mr.material,
                ffi_mr.sort_order,
                ffi_mr.enabled,
                ffi_mr.sort_layer,
                ffi_mr.casts_shadows,
            );
            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::SetMeshRenderer {
                    entity: e,
                    data: ffi_mr,
                },
            );
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        write_mesh_renderer(world, e, &ffi_mr);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// World pointer must be set. Entity must be alive with a MeshRenderer component.
/// This mutates the shared material asset immediately rather than the renderer
/// component. Scripts that need per-entity color should assign a distinct
/// material before changing color.
#[no_mangle]
pub unsafe extern "C" fn acacia_mesh_renderer_set_color(
    entity: FfiEntity,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let material = match world.get_component::<MeshRenderer>(e) {
            Some(mr) => mr.material,
            None => {
                set_last_error("entity has no MeshRenderer");
                return StatusCode::ComponentNotFound;
            }
        };
        let store = world.get_resource_mut::<acacia_material::MaterialStore>();
        if let Some(store) = store {
            if let Some(mat) = store.get_mut::<acacia_material::UnlitMaterial>(material) {
                mat.base_color = [r, g, b, a];
                return StatusCode::Ok;
            }
            if let Some(mat) = store.get_mut::<acacia_material::LitMaterial>(material) {
                mat.base_color = [r, g, b, a];
                return StatusCode::Ok;
            }
            if let Some(mat) = store.get_mut::<acacia_material::PbrMaterial>(material) {
                mat.base_color = [r, g, b, a];
                return StatusCode::Ok;
            }
        }
        set_last_error("material not found in store");
        StatusCode::InternalError
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

mod skinned;
#[cfg(all(test, feature = "acacia-animation"))]
use skinned::FFI_ERROR_I32;
pub use skinned::*;

/// # Safety
///
/// `out` must point to a valid, writable `FfiMeshFilter`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_mesh_filter_get(
    entity: FfiEntity,
    out: *mut FfiMeshFilter,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(mesh) = acacia_scripting_core::script_commands::overlay_get_mesh_filter(e) {
                unsafe { *out = FfiMeshFilter { mesh } };
                return StatusCode::Ok;
            }
        }
        match world.get_component::<MeshFilter>(e) {
            Some(filter) => {
                unsafe { *out = FfiMeshFilter::from(filter.clone()) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no MeshFilter");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `data` must point to a valid, readable `FfiMeshFilter`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_mesh_filter_set(
    entity: FfiEntity,
    data: *const FfiMeshFilter,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_filter = unsafe { *data };

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            acacia_scripting_core::script_commands::overlay_record_mesh_filter(e, ffi_filter.mesh);
            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::SetMeshFilter {
                    entity: e,
                    data: ffi_filter,
                },
            );
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        write_mesh_filter(world, e, &ffi_filter);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiDecal`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_decal_get(entity: FfiEntity, out: *mut FfiDecal) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(pending) = acacia_scripting_core::script_commands::overlay_get_decal(e) {
                unsafe { *out = ffi_from_pending_decal(&pending) };
                return StatusCode::Ok;
            }
        }
        match world.get_component::<Decal>(e) {
            Some(decal) => {
                unsafe { *out = FfiDecal::from(decal.clone()) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Decal");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `data` must point to a valid, readable `FfiDecal`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_decal_set(entity: FfiEntity, data: *const FfiDecal) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_decal = unsafe { *data };
    if let Err(status) = validate_decal(&ffi_decal) {
        return status;
    }

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            acacia_scripting_core::script_commands::overlay_record_decal(
                e,
                pending_decal_from_ffi(&ffi_decal),
            );
            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::SetDecal {
                    entity: e,
                    data: ffi_decal,
                },
            );
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        write_decal(world, e, &ffi_decal);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out` must point to a valid, writable `FfiBillboardRenderer`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_billboard_renderer_get(
    entity: FfiEntity,
    out: *mut FfiBillboardRenderer,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(pending) =
                acacia_scripting_core::script_commands::overlay_get_billboard_renderer(e)
            {
                unsafe { *out = ffi_from_pending_billboard_renderer(&pending) };
                return StatusCode::Ok;
            }
        }
        match world.get_component::<BillboardRenderer>(e) {
            Some(renderer) => {
                unsafe { *out = FfiBillboardRenderer::from(renderer.clone()) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no BillboardRenderer");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `data` must point to a valid, readable `FfiBillboardRenderer`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_billboard_renderer_set(
    entity: FfiEntity,
    data: *const FfiBillboardRenderer,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_renderer = unsafe { *data };
    if let Err(status) = validate_billboard_renderer(&ffi_renderer) {
        return status;
    }

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            acacia_scripting_core::script_commands::overlay_record_billboard_renderer(
                e,
                pending_billboard_renderer_from_ffi(&ffi_renderer),
            );
            crate::domain_commands::push_domain_command(
                crate::domain_commands::Render3dCommand::SetBillboardRenderer {
                    entity: e,
                    data: ffi_renderer,
                },
            );
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        write_billboard_renderer(world, e, &ffi_renderer);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
#[path = "mesh_renderer/tests.rs"]
mod tests;
