use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::{
    PendingBillboardRenderer, PendingDecal, PendingParticleSystem,
};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

use acacia_animation::{MorphTargetData, MorphTargetRef, MorphWeights};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::{AssetServer, Handle};
use acacia_mesh::Mesh;
use acacia_render::{
    BillboardRenderer, Decal, DecalChannels, MaterialId, MeshFilter, MeshRenderer, ParticleSystem,
    SkinInfluence, SkinnedMeshRenderer,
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

/// FFI-safe four-bone influence data for one skinned vertex.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiSkinInfluence {
    pub joint0: u16,
    pub joint1: u16,
    pub joint2: u16,
    pub joint3: u16,
    pub weight0: f32,
    pub weight1: f32,
    pub weight2: f32,
    pub weight3: f32,
}

impl From<FfiSkinInfluence> for SkinInfluence {
    fn from(ffi: FfiSkinInfluence) -> Self {
        SkinInfluence {
            joints: [ffi.joint0, ffi.joint1, ffi.joint2, ffi.joint3],
            weights: [ffi.weight0, ffi.weight1, ffi.weight2, ffi.weight3],
        }
    }
}

unsafe fn read_utf8<'a>(ptr: *const u8, len: i32, field: &str) -> Result<&'a str, StatusCode> {
    if ptr.is_null() || len < 0 {
        set_last_error(&format!("null or negative-length {field} pointer"));
        return Err(StatusCode::InvalidArgument);
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    std::str::from_utf8(bytes).map_err(|_| {
        set_last_error(&format!("invalid UTF-8 in {field}"));
        StatusCode::InvalidArgument
    })
}

fn require_blend_shape_entity(
    world: &World,
    entity: acacia_core::Entity,
) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    if world.get_component::<SkinnedMeshRenderer>(entity).is_none() {
        set_last_error("entity has no SkinnedMeshRenderer");
        return Err(StatusCode::ComponentNotFound);
    }
    if world.get_component::<MorphTargetRef>(entity).is_none() {
        set_last_error("entity has no blend shape target data");
        return Err(StatusCode::ComponentNotFound);
    }
    Ok(())
}

fn loaded_morph_targets(
    world: &mut World,
    entity: acacia_core::Entity,
) -> Result<std::sync::Arc<MorphTargetData>, StatusCode> {
    require_blend_shape_entity(world, entity)?;
    let morph_id = world
        .get_component::<MorphTargetRef>(entity)
        .map(|morph_ref| morph_ref.morphs.id())
        .unwrap_or(AssetId::NIL);
    if morph_id == AssetId::NIL {
        set_last_error("blend shape target asset is not assigned");
        return Err(StatusCode::ComponentNotFound);
    }
    if let Some(morphs) = world
        .get_component::<MorphTargetRef>(entity)
        .and_then(|morph_ref| morph_ref.morphs.get())
    {
        return Ok(morphs);
    }

    let replacement = world.get_resource::<AssetServer>().and_then(|server| {
        server.get_handle::<MorphTargetData>(morph_id).or_else(|| {
            server
                .has_catalog_entry(morph_id)
                .then(|| server.load::<MorphTargetData>(morph_id))
        })
    });
    if let Some(handle) = replacement {
        if let Some(morph_ref) = world.get_component_mut::<MorphTargetRef>(entity) {
            morph_ref.morphs = handle;
        }
    }

    world
        .get_component::<MorphTargetRef>(entity)
        .and_then(|morph_ref| morph_ref.morphs.get())
        .ok_or_else(|| {
            set_last_error("blend shape target asset is not loaded");
            StatusCode::InternalError
        })
}

fn copy_utf8_result(text: &str, out_ptr: *mut u8, out_len: i32) -> i32 {
    let bytes = text.as_bytes();
    if out_ptr.is_null() || out_len < bytes.len() as i32 {
        return -(bytes.len() as i32);
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, bytes.len());
    }
    bytes.len() as i32
}

fn set_blend_shape_weight_on_world(
    world: &mut World,
    entity: acacia_core::Entity,
    name: &str,
    weight: f32,
) -> StatusCode {
    if let Err(status) = require_blend_shape_entity(world, entity) {
        return status;
    }
    if !weight.is_finite() {
        set_last_error("blend shape weight must be finite");
        return StatusCode::InvalidArgument;
    }
    if let Some(weights) = world.get_component_mut::<MorphWeights>(entity) {
        weights.set_weight(name, weight);
    } else {
        let mut weights = MorphWeights::new();
        weights.set_weight(name, weight);
        world.add_component(entity, weights);
    }
    StatusCode::Ok
}

/// FFI-safe decal component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiDecal {
    pub material: [u8; 16],
    pub priority: i32,
    pub layer_mask: u32,
    pub channels: u8,
}

impl From<Decal> for FfiDecal {
    fn from(decal: Decal) -> Self {
        FfiDecal {
            material: *decal.material.uuid().as_bytes(),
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
            priority: ffi.priority,
            layer_mask: ffi.layer_mask,
            channels: DecalChannels::from_bits(ffi.channels),
        }
    }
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
        priority: ffi.priority,
        layer_mask: ffi.layer_mask,
        channels: ffi.channels,
    }
}

fn ffi_from_pending_decal(pending: &PendingDecal) -> FfiDecal {
    FfiDecal {
        material: pending.material,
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
            size: glam::Vec2::new(ffi.size_x.max(0.0), ffi.size_y.max(0.0)),
            sort_layer: ffi.sort_layer,
            sort_order: ffi.sort_order,
        }
    }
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

/// FFI-safe particle system component.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiParticleSystem {
    pub material: [u8; 16],
    pub duration: f32,
    pub emission_rate: f32,
    pub start_lifetime: f32,
    pub start_speed: f32,
    pub start_size_x: f32,
    pub start_size_y: f32,
    pub gravity_x: f32,
    pub gravity_y: f32,
    pub gravity_z: f32,
    pub max_particles: u32,
    pub sort_order: u16,
    pub enabled: u8,
    pub emitting: u8,
    pub looping: u8,
    pub sort_layer: u8,
}

impl From<ParticleSystem> for FfiParticleSystem {
    fn from(system: ParticleSystem) -> Self {
        FfiParticleSystem {
            material: *system.material.0.uuid().as_bytes(),
            duration: system.duration,
            emission_rate: system.emission_rate,
            start_lifetime: system.start_lifetime,
            start_speed: system.start_speed,
            start_size_x: system.start_size.x,
            start_size_y: system.start_size.y,
            gravity_x: system.gravity.x,
            gravity_y: system.gravity.y,
            gravity_z: system.gravity.z,
            max_particles: system.max_particles,
            sort_order: system.sort_order,
            enabled: if system.enabled { 1 } else { 0 },
            emitting: if system.emitting { 1 } else { 0 },
            looping: if system.looping { 1 } else { 0 },
            sort_layer: system.sort_layer,
        }
    }
}

impl From<FfiParticleSystem> for ParticleSystem {
    fn from(ffi: FfiParticleSystem) -> Self {
        let mut system = ParticleSystem::with_material(MaterialId(AssetId::from_uuid(
            uuid::Uuid::from_bytes(ffi.material),
        )));
        system.enabled = ffi.enabled != 0;
        system.emitting = ffi.emitting != 0;
        system.looping = ffi.looping != 0;
        system.duration = ffi.duration.max(0.0);
        system.max_particles = ffi.max_particles;
        system.emission_rate = ffi.emission_rate.max(0.0);
        system.start_lifetime = ffi.start_lifetime.max(0.0);
        system.start_speed = ffi.start_speed;
        system.start_size = glam::Vec2::new(ffi.start_size_x.max(0.0), ffi.start_size_y.max(0.0));
        system.gravity = glam::Vec3::new(ffi.gravity_x, ffi.gravity_y, ffi.gravity_z);
        system.sort_layer = ffi.sort_layer;
        system.sort_order = ffi.sort_order;
        system
    }
}

pub(crate) fn write_particle_system(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiParticleSystem,
) {
    world.add_component(entity, ParticleSystem::from(*data));
}

fn pending_particle_system_from_ffi(ffi: &FfiParticleSystem) -> PendingParticleSystem {
    PendingParticleSystem {
        material: ffi.material,
        duration: ffi.duration,
        emission_rate: ffi.emission_rate,
        start_lifetime: ffi.start_lifetime,
        start_speed: ffi.start_speed,
        start_size_x: ffi.start_size_x,
        start_size_y: ffi.start_size_y,
        gravity_x: ffi.gravity_x,
        gravity_y: ffi.gravity_y,
        gravity_z: ffi.gravity_z,
        max_particles: ffi.max_particles,
        sort_order: ffi.sort_order,
        enabled: ffi.enabled,
        emitting: ffi.emitting,
        looping: ffi.looping,
        sort_layer: ffi.sort_layer,
    }
}

fn ffi_from_pending_particle_system(pending: &PendingParticleSystem) -> FfiParticleSystem {
    FfiParticleSystem {
        material: pending.material,
        duration: pending.duration,
        emission_rate: pending.emission_rate,
        start_lifetime: pending.start_lifetime,
        start_speed: pending.start_speed,
        start_size_x: pending.start_size_x,
        start_size_y: pending.start_size_y,
        gravity_x: pending.gravity_x,
        gravity_y: pending.gravity_y,
        gravity_z: pending.gravity_z,
        max_particles: pending.max_particles,
        sort_order: pending.sort_order,
        enabled: pending.enabled,
        emitting: pending.emitting,
        looping: pending.looping,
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
                crate::domain_commands::DomainCommand::SetMeshRenderer {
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

/// # Safety
///
/// `matrices` must point to `matrix_count * 16` readable `f32` values in column-major order,
/// or be null when `matrix_count` is zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_skin_matrices(
    entity: FfiEntity,
    matrices: *const f32,
    matrix_count: u32,
) -> StatusCode {
    if matrix_count > 0 && matrices.is_null() {
        set_last_error("null skin matrix pointer");
        return StatusCode::InvalidArgument;
    }
    let Some(float_count) = (matrix_count as usize).checked_mul(16) else {
        set_last_error("skin matrix count overflow");
        return StatusCode::InvalidArgument;
    };

    let values = if float_count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(matrices, float_count) }
    };
    let mut skin_matrices = Vec::with_capacity(matrix_count as usize);
    for chunk in values.chunks_exact(16) {
        let mut cols = [0.0f32; 16];
        cols.copy_from_slice(chunk);
        skin_matrices.push(glam::Mat4::from_cols_array(&cols));
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        if let Some(renderer) = world.get_component_mut::<SkinnedMeshRenderer>(e) {
            renderer.skin_matrices = skin_matrices;
        } else {
            world.add_component(
                e,
                SkinnedMeshRenderer {
                    skin_matrices,
                    influences: Vec::new(),
                    morph_position_deltas: Vec::new(),
                    morph_normal_deltas: Vec::new(),
                },
            );
        }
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
/// `out_count` must point to a valid, writable `u32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_skin_matrix_count(
    entity: FfiEntity,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<SkinnedMeshRenderer>(e) {
            Some(renderer) => {
                unsafe { *out_count = renderer.skin_matrices.len() as u32 };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no SkinnedMeshRenderer");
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
/// `influences` must point to `influence_count` readable `FfiSkinInfluence` values,
/// or be null when `influence_count` is zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_skin_influences(
    entity: FfiEntity,
    influences: *const FfiSkinInfluence,
    influence_count: u32,
) -> StatusCode {
    if influence_count > 0 && influences.is_null() {
        set_last_error("null skin influence pointer");
        return StatusCode::InvalidArgument;
    }
    let values = if influence_count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(influences, influence_count as usize) }
    };
    let skin_influences = values.iter().copied().map(SkinInfluence::from).collect();

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        if let Some(renderer) = world.get_component_mut::<SkinnedMeshRenderer>(e) {
            renderer.influences = skin_influences;
        } else {
            world.add_component(
                e,
                SkinnedMeshRenderer {
                    skin_matrices: Vec::new(),
                    influences: skin_influences,
                    morph_position_deltas: Vec::new(),
                    morph_normal_deltas: Vec::new(),
                },
            );
        }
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
/// `out_count` must point to a valid, writable `u32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_skin_influence_count(
    entity: FfiEntity,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<SkinnedMeshRenderer>(e) {
            Some(renderer) => {
                unsafe { *out_count = renderer.influences.len() as u32 };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no SkinnedMeshRenderer");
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
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_set_blend_shape_weight(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    weight: f32,
) -> StatusCode {
    let name = match unsafe { read_utf8(name_ptr, name_len, "blend shape name") } {
        Ok(name) => name,
        Err(status) => return status,
    };
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        set_blend_shape_weight_on_world(world, e, name, weight)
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
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out_weight` must
/// point to a valid, writable `f32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_weight(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_weight: *mut f32,
) -> StatusCode {
    if out_weight.is_null() {
        set_last_error("null blend shape weight output pointer");
        return StatusCode::InvalidArgument;
    }
    let name = match unsafe { read_utf8(name_ptr, name_len, "blend shape name") } {
        Ok(name) => name,
        Err(status) => return status,
    };
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Err(status) = require_blend_shape_entity(world, e) {
            return status;
        }
        let weight = world
            .get_component::<MorphWeights>(e)
            .map(|weights| weights.get_weight(name))
            .unwrap_or(0.0);
        unsafe { *out_weight = weight };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_skinned_mesh_renderer_clear_blend_shape_weights(
    entity: FfiEntity,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if let Err(status) = require_blend_shape_entity(world, e) {
            return status;
        }
        if let Some(weights) = world.get_component_mut::<MorphWeights>(e) {
            weights.weights.clear();
        }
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
/// `out_count` must point to a valid, writable `u32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_count(
    entity: FfiEntity,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null blend shape count output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let morphs = match loaded_morph_targets(world, e) {
            Ok(morphs) => morphs,
            Err(status) => return status,
        };
        unsafe { *out_count = morphs.targets.len().min(u32::MAX as usize) as u32 };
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
/// `out_buf` must point to at least `out_len` writable bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_name(
    entity: FfiEntity,
    index: u32,
    out_buf: *mut u8,
    out_len: i32,
) -> i32 {
    if out_len < 0 {
        set_last_error("negative blend shape name buffer length");
        return 0;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let morphs = match loaded_morph_targets(world, e) {
            Ok(morphs) => morphs,
            Err(_) => return 0,
        };
        let Some(target) = morphs.targets.get(index as usize) else {
            return 0;
        };
        copy_utf8_result(&target.name, out_buf, out_len)
    }) {
        Some(len) => len,
        None => {
            set_last_error("no world pointer set");
            0
        }
    }
}

/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out_index` must
/// point to a valid, writable `i32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_find_blend_shape(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_index: *mut i32,
) -> StatusCode {
    if out_index.is_null() {
        set_last_error("null blend shape index output pointer");
        return StatusCode::InvalidArgument;
    }
    let name = match unsafe { read_utf8(name_ptr, name_len, "blend shape name") } {
        Ok(name) => name,
        Err(status) => return status,
    };
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let morphs = match loaded_morph_targets(world, e) {
            Ok(morphs) => morphs,
            Err(status) => return status,
        };
        let index = morphs
            .targets
            .iter()
            .position(|target| target.name == name)
            .map(|index| index as i32)
            .unwrap_or(-1);
        unsafe { *out_index = index };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_skinned_mesh_renderer_set_blend_shape_weight_index(
    entity: FfiEntity,
    index: u32,
    weight: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let morphs = match loaded_morph_targets(world, e) {
            Ok(morphs) => morphs,
            Err(status) => return status,
        };
        let Some(target) = morphs.targets.get(index as usize) else {
            set_last_error("blend shape index is out of range");
            return StatusCode::InvalidArgument;
        };
        let name = target.name.clone();
        set_blend_shape_weight_on_world(world, e, &name, weight)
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
/// `out_weight` must point to a valid, writable `f32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_skinned_mesh_renderer_get_blend_shape_weight_index(
    entity: FfiEntity,
    index: u32,
    out_weight: *mut f32,
) -> StatusCode {
    if out_weight.is_null() {
        set_last_error("null blend shape weight output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        let morphs = match loaded_morph_targets(world, e) {
            Ok(morphs) => morphs,
            Err(status) => return status,
        };
        let Some(target) = morphs.targets.get(index as usize) else {
            set_last_error("blend shape index is out of range");
            return StatusCode::InvalidArgument;
        };
        let weight = world
            .get_component::<MorphWeights>(e)
            .map(|weights| weights.get_weight(&target.name))
            .unwrap_or(0.0);
        unsafe { *out_weight = weight };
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
                crate::domain_commands::DomainCommand::SetMeshFilter {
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
                crate::domain_commands::DomainCommand::SetDecal {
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
                crate::domain_commands::DomainCommand::SetBillboardRenderer {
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

/// # Safety
///
/// `out` must point to a valid, writable `FfiParticleSystem`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_particle_system_get(
    entity: FfiEntity,
    out: *mut FfiParticleSystem,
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
                acacia_scripting_core::script_commands::overlay_get_particle_system(e)
            {
                unsafe { *out = ffi_from_pending_particle_system(&pending) };
                return StatusCode::Ok;
            }
        }
        match world.get_component::<ParticleSystem>(e) {
            Some(system) => {
                unsafe { *out = FfiParticleSystem::from(system.clone()) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no ParticleSystem");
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
/// `data` must point to a valid, readable `FfiParticleSystem`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_particle_system_set(
    entity: FfiEntity,
    data: *const FfiParticleSystem,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_system = unsafe { *data };

    if acacia_scripting_core::script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            acacia_scripting_core::script_commands::overlay_record_particle_system(
                e,
                pending_particle_system_from_ffi(&ffi_system),
            );
            crate::domain_commands::push_domain_command(
                crate::domain_commands::DomainCommand::SetParticleSystem {
                    entity: e,
                    data: ffi_system,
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
        write_particle_system(world, e, &ffi_system);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_particle_system_emit(entity: FfiEntity, count: u32) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(system) = world.get_component_mut::<ParticleSystem>(e) else {
            set_last_error("entity has no ParticleSystem");
            return StatusCode::ComponentNotFound;
        };
        system.emit(count);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_particle_system_clear(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(system) = world.get_component_mut::<ParticleSystem>(e) else {
            set_last_error("entity has no ParticleSystem");
            return StatusCode::ComponentNotFound;
        };
        system.clear();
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
/// `out_count` must point to a valid, writable `u32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_particle_system_get_particle_count(
    entity: FfiEntity,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(system) = world.get_component::<ParticleSystem>(e) else {
            set_last_error("entity has no ParticleSystem");
            return StatusCode::ComponentNotFound;
        };
        unsafe { *out_count = system.particle_count().min(u32::MAX as usize) as u32 };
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
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<BillboardRenderer>("BillboardRenderer3D");
        world.register_component::<Decal>("Decal3D");
        world.register_component::<MeshFilter>("MeshFilter3D");
        world.register_component::<MeshRenderer>("MeshRenderer3D");
        world.register_component::<MorphTargetRef>("MorphTargetRef");
        world.register_component::<MorphWeights>("MorphWeights");
        world.register_component::<ParticleSystem>("ParticleSystem3D");
        world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer3D");
        world
    }

    #[test]
    fn mesh_renderer_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let uuid = uuid::Uuid::new_v4();
        let mr = FfiMeshRenderer {
            material: *uuid.as_bytes(),
            sort_order: 42,
            enabled: 1,
            sort_layer: 3,
            casts_shadows: 1,
        };

        let status = unsafe { acacia_mesh_renderer_set(entity, &mr as *const FfiMeshRenderer) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiMeshRenderer {
            material: [0u8; 16],
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
            casts_shadows: 0,
        };
        let status = unsafe { acacia_mesh_renderer_get(entity, &mut out as *mut FfiMeshRenderer) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.material, *uuid.as_bytes());
        assert_eq!(out.enabled, 1);
        assert_eq!(out.sort_layer, 3);
        assert_eq!(out.sort_order, 42);
        assert_eq!(out.casts_shadows, 1);

        clear_world_ptr();
    }

    #[test]
    fn deferred_mesh_renderer_reads_pending_write_and_flushes() {
        use acacia_scripting_core::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
        };

        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let material = uuid::Uuid::new_v4();
        let mr = FfiMeshRenderer {
            material: *material.as_bytes(),
            sort_order: 9,
            enabled: 1,
            sort_layer: 2,
            casts_shadows: 0,
        };

        enter_deferred();
        begin_script_overlay();

        let status = unsafe { acacia_mesh_renderer_set(entity, &mr as *const FfiMeshRenderer) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiMeshRenderer {
            material: [0u8; 16],
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
            casts_shadows: 0,
        };
        let status = unsafe { acacia_mesh_renderer_get(entity, &mut out as *mut FfiMeshRenderer) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, mr);
        assert!(world.get_component::<MeshRenderer>(e).is_none());

        end_script_overlay();
        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        let live = world.get_component::<MeshRenderer>(e).unwrap();
        assert_eq!(*live.material.0.uuid().as_bytes(), *material.as_bytes());
        assert_eq!(live.sort_order, 9);

        clear_world_ptr();
    }

    #[test]
    fn mesh_renderer_get_no_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut out = FfiMeshRenderer {
            material: [0u8; 16],
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
            casts_shadows: 0,
        };
        let status = unsafe { acacia_mesh_renderer_get(entity, &mut out as *mut FfiMeshRenderer) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn mesh_filter_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let uuid = uuid::Uuid::new_v4();
        let filter = FfiMeshFilter {
            mesh: *uuid.as_bytes(),
        };

        let status = unsafe { acacia_mesh_filter_set(entity, &filter as *const FfiMeshFilter) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiMeshFilter { mesh: [0u8; 16] };
        let status = unsafe { acacia_mesh_filter_get(entity, &mut out as *mut FfiMeshFilter) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.mesh, *uuid.as_bytes());

        clear_world_ptr();
    }

    #[test]
    fn deferred_decal_reads_pending_write_and_flushes() {
        use acacia_scripting_core::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
        };

        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let material = uuid::Uuid::new_v4();
        let decal = FfiDecal {
            material: *material.as_bytes(),
            priority: 12,
            layer_mask: 7,
            channels: DecalChannels::ALBEDO.bits(),
        };

        enter_deferred();
        begin_script_overlay();

        let status = unsafe { acacia_decal_set(entity, &decal as *const FfiDecal) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiDecal {
            material: [0u8; 16],
            priority: 0,
            layer_mask: 0,
            channels: 0,
        };
        let status = unsafe { acacia_decal_get(entity, &mut out as *mut FfiDecal) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, decal);
        assert!(world.get_component::<Decal>(e).is_none());

        end_script_overlay();
        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        let live = world.get_component::<Decal>(e).unwrap();
        assert_eq!(*live.material.uuid().as_bytes(), *material.as_bytes());
        assert_eq!(live.priority, 12);

        clear_world_ptr();
    }

    #[test]
    fn skinned_mesh_renderer_skin_data_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let matrices = [
            1.0f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 2.0, 3.0, 4.0, 1.0, 0.5,
            0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 1.0, 2.0, 3.0, 1.0,
        ];
        let status =
            unsafe { acacia_skinned_mesh_renderer_set_skin_matrices(entity, matrices.as_ptr(), 2) };
        assert_eq!(status, StatusCode::Ok);

        let influences = [
            FfiSkinInfluence {
                joint0: 0,
                joint1: 1,
                joint2: 2,
                joint3: 3,
                weight0: 0.4,
                weight1: 0.3,
                weight2: 0.2,
                weight3: 0.1,
            },
            FfiSkinInfluence {
                joint0: 4,
                joint1: 5,
                joint2: 6,
                joint3: 7,
                weight0: 1.0,
                weight1: 0.0,
                weight2: 0.0,
                weight3: 0.0,
            },
        ];
        let status = unsafe {
            acacia_skinned_mesh_renderer_set_skin_influences(entity, influences.as_ptr(), 2)
        };
        assert_eq!(status, StatusCode::Ok);

        let mut matrix_count = 0u32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_skin_matrix_count(
                entity,
                &mut matrix_count as *mut u32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(matrix_count, 2);

        let mut influence_count = 0u32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_skin_influence_count(
                entity,
                &mut influence_count as *mut u32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(influence_count, 2);

        clear_world_ptr();
    }

    #[test]
    fn skinned_mesh_renderer_blend_shape_weight_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        let morph_id = AssetId::new();
        world.add_component(native_entity, SkinnedMeshRenderer::default());
        world.add_component(
            native_entity,
            MorphTargetRef {
                morphs: Handle::<MorphTargetData>::new(morph_id),
            },
        );

        let name = b"mouthSmileLeft";
        let status = unsafe {
            acacia_skinned_mesh_renderer_set_blend_shape_weight(
                entity,
                name.as_ptr(),
                name.len() as i32,
                0.65,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut weight = 0.0f32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_weight(
                entity,
                name.as_ptr(),
                name.len() as i32,
                &mut weight as *mut f32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!((weight - 0.65).abs() < 1e-5);

        assert_eq!(
            acacia_skinned_mesh_renderer_clear_blend_shape_weights(entity),
            StatusCode::Ok
        );
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_weight(
                entity,
                name.as_ptr(),
                name.len() as i32,
                &mut weight as *mut f32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(weight, 0.0);

        clear_world_ptr();
    }

    #[test]
    fn skinned_mesh_renderer_blend_shape_index_queries_loaded_targets() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let native_entity = acacia_core::Entity::from(entity);
        let morph_id = AssetId::new();
        let morphs = MorphTargetData {
            vertex_count: 1,
            targets: vec![
                acacia_animation::MorphTarget {
                    name: "Blink".to_string(),
                    position_deltas: vec![[0.0, 0.1, 0.0]],
                    normal_deltas: vec![[0.0, 0.0, 0.0]],
                },
                acacia_animation::MorphTarget {
                    name: "Smile".to_string(),
                    position_deltas: vec![[0.2, 0.0, 0.0]],
                    normal_deltas: vec![[0.0, 0.0, 0.0]],
                },
            ],
        };
        let handle = Handle::<MorphTargetData>::new(morph_id);
        assert!(handle.set_loading());
        assert!(handle.set_loaded(morphs));
        world.add_component(native_entity, SkinnedMeshRenderer::default());
        world.add_component(native_entity, MorphTargetRef { morphs: handle });

        let mut count = 0u32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_count(entity, &mut count as *mut u32)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 2);

        let required = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_name(entity, 1, std::ptr::null_mut(), 0)
        };
        assert_eq!(required, -5);
        let mut name_buf = [0u8; 8];
        let written = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_name(
                entity,
                1,
                name_buf.as_mut_ptr(),
                name_buf.len() as i32,
            )
        };
        assert_eq!(written, 5);
        assert_eq!(&name_buf[..written as usize], b"Smile");

        let mut index = -2i32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_find_blend_shape(
                entity,
                b"Blink".as_ptr(),
                5,
                &mut index as *mut i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(index, 0);

        let status = acacia_skinned_mesh_renderer_set_blend_shape_weight_index(entity, 1, 0.4);
        assert_eq!(status, StatusCode::Ok);
        let mut weight = 0.0f32;
        let status = unsafe {
            acacia_skinned_mesh_renderer_get_blend_shape_weight_index(
                entity,
                1,
                &mut weight as *mut f32,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!((weight - 0.4).abs() < 1e-5);

        clear_world_ptr();
    }

    #[test]
    fn decal_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let uuid = uuid::Uuid::new_v4();
        let decal = FfiDecal {
            material: *uuid.as_bytes(),
            priority: 7,
            layer_mask: 0b1010,
            channels: (DecalChannels::ALBEDO | DecalChannels::ROUGHNESS).bits(),
        };

        let status = unsafe { acacia_decal_set(entity, &decal as *const FfiDecal) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiDecal {
            material: [0u8; 16],
            priority: 0,
            layer_mask: 0,
            channels: 0,
        };
        let status = unsafe { acacia_decal_get(entity, &mut out as *mut FfiDecal) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.material, *uuid.as_bytes());
        assert_eq!(out.priority, 7);
        assert_eq!(out.layer_mask, 0b1010);
        assert_eq!(
            out.channels,
            (DecalChannels::ALBEDO | DecalChannels::ROUGHNESS).bits()
        );

        clear_world_ptr();
    }

    #[test]
    fn billboard_renderer_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let uuid = uuid::Uuid::new_v4();
        let billboard = FfiBillboardRenderer {
            material: *uuid.as_bytes(),
            size_x: 2.0,
            size_y: 3.0,
            sort_order: 9,
            enabled: 1,
            sort_layer: 4,
        };

        let status = unsafe {
            acacia_billboard_renderer_set(entity, &billboard as *const FfiBillboardRenderer)
        };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiBillboardRenderer {
            material: [0u8; 16],
            size_x: 0.0,
            size_y: 0.0,
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
        };
        let status =
            unsafe { acacia_billboard_renderer_get(entity, &mut out as *mut FfiBillboardRenderer) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.material, *uuid.as_bytes());
        assert_eq!(out.size_x, 2.0);
        assert_eq!(out.size_y, 3.0);
        assert_eq!(out.sort_order, 9);
        assert_eq!(out.enabled, 1);
        assert_eq!(out.sort_layer, 4);

        clear_world_ptr();
    }

    #[test]
    fn particle_system_round_trip_emit_and_clear() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let uuid = uuid::Uuid::new_v4();
        let particles = FfiParticleSystem {
            material: *uuid.as_bytes(),
            duration: 4.0,
            emission_rate: 12.0,
            start_lifetime: 2.0,
            start_speed: 1.5,
            start_size_x: 0.5,
            start_size_y: 0.75,
            gravity_x: 0.0,
            gravity_y: -9.8,
            gravity_z: 0.0,
            max_particles: 3,
            sort_order: 6,
            enabled: 1,
            emitting: 1,
            looping: 0,
            sort_layer: 2,
        };

        let status =
            unsafe { acacia_particle_system_set(entity, &particles as *const FfiParticleSystem) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiParticleSystem {
            material: [0u8; 16],
            duration: 0.0,
            emission_rate: 0.0,
            start_lifetime: 0.0,
            start_speed: 0.0,
            start_size_x: 0.0,
            start_size_y: 0.0,
            gravity_x: 0.0,
            gravity_y: 0.0,
            gravity_z: 0.0,
            max_particles: 0,
            sort_order: 0,
            enabled: 0,
            emitting: 0,
            looping: 0,
            sort_layer: 0,
        };
        let status =
            unsafe { acacia_particle_system_get(entity, &mut out as *mut FfiParticleSystem) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.material, *uuid.as_bytes());
        assert_eq!(out.duration, 4.0);
        assert_eq!(out.max_particles, 3);
        assert_eq!(out.looping, 0);
        assert_eq!(out.sort_layer, 2);

        assert_eq!(acacia_particle_system_emit(entity, 5), StatusCode::Ok);
        let mut count = 0u32;
        let status =
            unsafe { acacia_particle_system_get_particle_count(entity, &mut count as *mut u32) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 3);
        assert_eq!(acacia_particle_system_clear(entity), StatusCode::Ok);
        let status =
            unsafe { acacia_particle_system_get_particle_count(entity, &mut count as *mut u32) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 0);

        clear_world_ptr();
    }

    #[test]
    fn mesh_renderer_get_null_ptr() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_mesh_renderer_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn mesh_renderer_get_dead_entity() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut out = FfiMeshRenderer {
            material: [0u8; 16],
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
            casts_shadows: 0,
        };
        let status = unsafe { acacia_mesh_renderer_get(entity, &mut out as *mut FfiMeshRenderer) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn mesh_renderer_get_no_world() {
        clear_world_ptr();
        let mut out = FfiMeshRenderer {
            material: [0u8; 16],
            sort_order: 0,
            enabled: 0,
            sort_layer: 0,
            casts_shadows: 0,
        };
        let status =
            unsafe { acacia_mesh_renderer_get(FfiEntity(1), &mut out as *mut FfiMeshRenderer) };
        assert_eq!(status, StatusCode::InternalError);
    }
}
