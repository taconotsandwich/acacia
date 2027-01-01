//! Engine-facing 3D camera, morph, exposure, and cloud helpers that sit
//! outside the game script API.

use acacia_core::Matrix4x4;
use std::sync::Arc;

use acacia_loader::Handle;
use acacia_mesh::Mesh;

use crate::camera_lens::CameraLens;
use crate::camera3d::Camera3D;
use crate::components::{BillboardRendererError, MeshFilter, MeshRenderer};
use crate::environment_passes::CloudQuality;
use crate::exposure::ExposureMetering;
use crate::global_illumination::GlobalIllumination;
use crate::instanced_mesh::{self, InstancedMeshError, InstancedMeshRenderer};
use crate::material_overrides::MaterialOverrideError;
use crate::runtime_mesh::{RuntimeMeshError, RuntimeMeshHandle, RuntimeMeshRegistry};
use crate::skinned_mesh::{MorphTargetSet, MorphWeight, SkinnedMeshRenderer};

pub use crate::instanced_mesh::{InstancedMeshHeader, MAX_INSTANCED_MESH_INSTANCES};
pub use crate::mesh_ref::{MeshRefParts, MeshRefWireError, mesh_ref_from_parts, mesh_ref_from_wire, mesh_ref_to_wire};

/// The EV100 computed from `camera`'s lens aperture, shutter time cut to
/// `frame_interval`, and ISO.
pub fn camera_3d_physical_ev100(camera: &Camera3D, frame_interval: Option<f32>) -> Option<f32> {
    camera.physical_ev100_internal(frame_interval)
}

/// Fraction of the scene-depth extent marched along each axis for `quality`.
pub const fn cloud_quality_resolution_scale(quality: CloudQuality) -> f32 {
    match quality {
        CloudQuality::Reference => 1.0,
        CloudQuality::Low => 0.25,
        CloudQuality::Medium | CloudQuality::High => 0.5,
    }
}

/// Shader index identifying `metering`.
pub const fn exposure_metering_index(metering: ExposureMetering) -> u32 {
    metering as u32
}

/// Build a [`MeshFilter`] bound to an asset `Handle<Mesh>`.
pub fn mesh_filter_from_handle(mesh: Handle<Mesh>) -> MeshFilter {
    MeshFilter::from_asset_handle(mesh)
}

/// Borrow `filter`'s authored asset `Handle<Mesh>`.
pub fn mesh_filter_handle(filter: &MeshFilter) -> &Handle<Mesh> {
    &filter.mesh
}

/// Replace `filter`'s authored asset `Handle<Mesh>`, clearing any runtime mesh override.
pub fn mesh_filter_set_handle(filter: &mut MeshFilter, mesh: Handle<Mesh>) {
    filter.set_asset_handle(mesh);
}

/// The runtime mesh handle assigned to `filter`, if any.
pub const fn mesh_filter_runtime_handle(filter: &MeshFilter) -> Option<RuntimeMeshHandle> {
    filter.runtime_mesh
}

/// Decode raw generational handle bits into a [`RuntimeMeshHandle`], returning
/// `None` when generation is zero.
pub const fn runtime_mesh_handle_from_bits(bits: u64) -> Option<RuntimeMeshHandle> {
    RuntimeMeshHandle::from_bits(bits)
}

/// Remove `handle` from `world`'s [`RuntimeMeshRegistry`] and destroy any
/// cached GPU buffers in [`crate::MeshGpuStore`].
///
/// Returns `None` when `world` has no [`RuntimeMeshRegistry`], `Some(true)`
/// when the handle was live and removed, and `Some(false)` when it was already
/// destroyed or unknown.
pub fn destroy_runtime_mesh(world: &mut acacia_ecs::World, handle: RuntimeMeshHandle) -> Option<bool> {
    let destroyed = world.get_resource_mut::<RuntimeMeshRegistry>()?.destroy(handle);
    if destroyed {
        world.resource_scope::<crate::MeshGpuStore, _>(|world, mut store| {
            if let Some(mut buffers) = world.get_resource_mut::<acacia_gpu::BufferStore>() {
                store.remove_runtime(handle, &mut buffers);
            }
        });
    }
    Some(destroyed)
}

/// Route an off-thread destruction of `handle` (when no world is bound on the
/// calling thread, such as the CLR finalizer thread) onto its owning
/// [`RuntimeMeshRegistry`]'s dropped queue. Returns `true` when queued or when
/// that registry has already been dropped, and `false` for an unknown handle.
pub fn queue_finalized_runtime_mesh(handle: RuntimeMeshHandle) -> bool {
    matches!(
        RuntimeMeshRegistry::queue_finalized(handle),
        acacia_gpu::FinalizeOutcome::Queued | acacia_gpu::FinalizeOutcome::WorldDropped
    )
}

/// Drain every dropped runtime mesh queued on `world`'s
/// [`RuntimeMeshRegistry`], freeing its CPU and cached GPU buffers.
pub fn drain_dropped_runtime_meshes(world: &mut acacia_ecs::World) {
    use acacia_ecs::{IntoSystem, System};
    let mut system = crate::plugin::destroy_dropped_runtime_meshes_system.into_system();
    system.initialize(world);
    system.run(world);
}

/// Resolve the loaded CPU mesh of `filter`, consulting `runtime_meshes` when a
/// runtime handle is assigned or the asset handle otherwise.
pub fn mesh_filter_resolve_mesh(
    filter: &MeshFilter,
    runtime_meshes: Option<&RuntimeMeshRegistry>,
) -> Option<Arc<Mesh>> {
    filter.resolve_mesh(runtime_meshes)
}

/// Read `filter`'s derived LOD mesh list.
pub fn mesh_filter_lod_meshes(filter: &MeshFilter) -> &[Handle<Mesh>] {
    &filter.lod_meshes
}

/// Mutable access to `filter`'s derived LOD mesh list for hydration and LOD bridging.
pub fn mesh_filter_lod_meshes_mut(filter: &mut MeshFilter) -> &mut Vec<Handle<Mesh>> {
    &mut filter.lod_meshes
}

/// Replace `filter`'s derived LOD mesh list.
pub fn mesh_filter_set_lod_meshes(filter: &mut MeshFilter, lod_meshes: Vec<Handle<Mesh>>) {
    filter.lod_meshes = lod_meshes;
}

/// Builder setting `filter`'s derived LOD mesh list.
#[must_use]
pub fn mesh_filter_with_lod_meshes(mut filter: MeshFilter, lod_meshes: Vec<Handle<Mesh>>) -> MeshFilter {
    filter.lod_meshes = lod_meshes;
    filter
}

/// Resolve `filter`'s asset mesh handle for LOD `level`.
pub fn mesh_filter_lod_mesh(filter: &MeshFilter, level: u8) -> &Handle<Mesh> {
    filter.lod_mesh_handle(level)
}

/// Set `renderer`'s baked global illumination mode. Scripts cannot change bake
/// layout at runtime.
pub fn set_mesh_renderer_global_illumination(renderer: &mut MeshRenderer, global_illumination: GlobalIllumination) {
    renderer.global_illumination = global_illumination;
}

/// Set `renderer`'s lightmap texel-density scale. Scripts cannot change bake
/// layout at runtime.
pub fn set_mesh_renderer_lightmap_scale(renderer: &mut MeshRenderer, lightmap_scale: f32) {
    renderer.lightmap_scale = lightmap_scale;
}

/// Active morph target set bound to `renderer`, if any.
pub fn skinned_mesh_morph_targets(renderer: &SkinnedMeshRenderer) -> Option<&Arc<MorphTargetSet>> {
    renderer.morph_targets_internal()
}

/// Active morph weights bound to `renderer`.
pub fn skinned_mesh_morph_weights(renderer: &SkinnedMeshRenderer) -> &[MorphWeight] {
    renderer.morph_weights_internal()
}

/// Bind morph targets and active weights to `renderer`; an empty slice clears morphs.
pub fn skinned_mesh_set_morphs(
    renderer: &mut SkinnedMeshRenderer,
    targets: Arc<MorphTargetSet>,
    weights: Vec<MorphWeight>,
) {
    renderer.set_morphs_internal(targets, weights);
}

/// Revision counter incremented whenever `renderer`'s deformed geometry inputs change.
pub const fn skinned_mesh_geometry_revision(renderer: &SkinnedMeshRenderer) -> u64 {
    renderer.geometry_revision_internal()
}

/// Byte offset of `projection_type` within [`Camera3D`] for conflict tracking.
pub const fn camera_3d_projection_type_offset() -> usize {
    core::mem::offset_of!(Camera3D, projection_type)
}

/// Byte offset of the lens's `field_of_view` within [`Camera3D`] for conflict
/// tracking.
pub const fn camera_3d_lens_field_of_view_offset() -> usize {
    core::mem::offset_of!(Camera3D, lens) + core::mem::offset_of!(CameraLens, field_of_view)
}

/// Byte offset of `clear_color` within [`Camera3D`] for conflict tracking.
pub const fn camera_3d_clear_color_offset() -> usize {
    core::mem::offset_of!(Camera3D, clear_color)
}

/// Revision counter incremented whenever `renderer`'s morph inputs change.
pub const fn skinned_mesh_morph_revision(renderer: &SkinnedMeshRenderer) -> u64 {
    renderer.morph_revision_internal()
}

/// Borrow `renderer`'s authored asset `Handle<Mesh>`.
pub fn instanced_mesh_renderer_handle(renderer: &InstancedMeshRenderer) -> &Handle<Mesh> {
    &renderer.mesh
}

/// Replace `renderer`'s authored asset `Handle<Mesh>`, clearing any runtime mesh.
pub fn instanced_mesh_renderer_set_handle(renderer: &mut InstancedMeshRenderer, mesh: Handle<Mesh>) {
    renderer.set_asset_handle(mesh);
}

/// Build an [`InstancedMeshRenderer`] bound to an asset `Handle<Mesh>`.
pub fn instanced_mesh_renderer_from_handle(mesh: Handle<Mesh>) -> InstancedMeshRenderer {
    let mut renderer = InstancedMeshRenderer::default();
    renderer.set_asset_handle(mesh);
    renderer
}

/// Stable FFI discriminant of an [`InstancedMeshError`].
pub const fn instanced_mesh_error_code(error: InstancedMeshError) -> u8 {
    error.code()
}

/// Pure validation for writing authored header fields on an
/// [`InstancedMeshRenderer`].
pub fn check_set_instanced_mesh_header(
    current: InstancedMeshHeader,
    next: InstancedMeshHeader,
) -> Result<InstancedMeshHeader, InstancedMeshError> {
    instanced_mesh::check_set_header(current, next)
}

/// Infallible apply for writing validated header fields onto `target`.
pub fn apply_set_instanced_mesh_header(target: &mut InstancedMeshRenderer, header: InstancedMeshHeader) {
    instanced_mesh::apply_set_header(target, header);
}

/// Pure validation for [`InstancedMeshRenderer::set_visible_count`].
pub fn check_set_instanced_mesh_visible_count(count: usize, visible: usize) -> Result<usize, InstancedMeshError> {
    instanced_mesh::check_set_visible_count(count, visible)
}

/// Infallible apply for [`InstancedMeshRenderer::set_visible_count`].
pub fn apply_set_instanced_mesh_visible_count(target: &mut InstancedMeshRenderer, visible: usize) {
    instanced_mesh::apply_set_visible_count(target, visible);
}

/// Pure validation for [`InstancedMeshRenderer::set_transforms`].
pub fn check_set_instanced_mesh_transforms(transforms: &[Matrix4x4]) -> Result<(), InstancedMeshError> {
    instanced_mesh::check_set_transforms(transforms)
}

/// Infallible apply for [`InstancedMeshRenderer::set_transforms`].
pub fn apply_set_instanced_mesh_transforms(target: &mut InstancedMeshRenderer, transforms: Vec<Matrix4x4>) {
    instanced_mesh::apply_set_transforms(target, transforms);
}

/// Pure validation for [`InstancedMeshRenderer::set_transforms_range`].
pub fn check_set_instanced_mesh_transforms_range(
    count: usize,
    start: usize,
    transforms: &[Matrix4x4],
) -> Result<(), InstancedMeshError> {
    instanced_mesh::check_set_transforms_range(count, start, transforms)
}

/// Infallible apply for [`InstancedMeshRenderer::set_transforms_range`].
pub fn apply_set_instanced_mesh_transforms_range(
    target: &mut InstancedMeshRenderer,
    start: usize,
    transforms: &[Matrix4x4],
) {
    instanced_mesh::apply_set_transforms_range(target, start, transforms);
}

/// Pure validation for [`InstancedMeshRenderer::set_transform`].
pub fn check_set_instanced_mesh_transform(
    count: usize,
    index: usize,
    transform: Matrix4x4,
) -> Result<Matrix4x4, InstancedMeshError> {
    instanced_mesh::check_set_transform(count, index, transform)
}

/// Infallible apply for [`InstancedMeshRenderer::set_transform`].
pub fn apply_set_instanced_mesh_transform(target: &mut InstancedMeshRenderer, index: usize, transform: Matrix4x4) {
    instanced_mesh::apply_set_transform(target, index, transform);
}

/// Infallible apply for [`InstancedMeshRenderer::clear`].
pub fn apply_clear_instanced_mesh(target: &mut InstancedMeshRenderer) {
    instanced_mesh::apply_clear(target);
}

mod material_overrides;

pub use material_overrides::{
    MAX_MATERIAL_OVERRIDES, MaterialBindingLayouts, MaterialOverrideEntry, MaterialOverrideIndex,
    MaterialOverrideRemovals, MaterialOverrideValue, MaterialOverrideWrite, MaterialOverridesState, PropertyCheck,
    apply_clear, apply_clear_all, apply_set, bind_material_overrides, check_set_texture, check_set_uniform,
    install_material_overrides, material_property_key_bits, material_property_key_from_bits, override_value,
    property_check, renderer_material, reserve_entries, world_renderer_material,
};

/// The place of `error` in C# `BillboardRendererError`.
pub const fn billboard_renderer_error_code(error: BillboardRendererError) -> u8 {
    match error {
        BillboardRendererError::InvalidSize => 0,
    }
}

/// The place of `error` in C# `RuntimeMeshError`.
pub const fn runtime_mesh_error_code(error: RuntimeMeshError) -> u8 {
    match error {
        RuntimeMeshError::EmptyPositions => 0,
        RuntimeMeshError::EmptyIndices => 1,
        RuntimeMeshError::IndicesNotTriangular { .. } => 2,
        RuntimeMeshError::IndexOutOfRange { .. } => 3,
        RuntimeMeshError::ChannelLengthMismatch { .. } => 4,
        RuntimeMeshError::NonFiniteVertexData { .. } => 5,
        RuntimeMeshError::MissingResource(_) => 6,
        RuntimeMeshError::InvalidHandle => 7,
    }
}

/// The place of `error` in C# `MaterialOverrideError`.
pub const fn material_override_error_code(error: MaterialOverrideError) -> u8 {
    match error {
        MaterialOverrideError::MissingRenderer => 0,
        MaterialOverrideError::SeveralRenderers => 1,
        MaterialOverrideError::MissingMaterialLayouts => 2,
        MaterialOverrideError::UnknownProperty { .. } => 3,
        MaterialOverrideError::PropertyKindMismatch { .. } => 4,
        MaterialOverrideError::PropertyKeyCollision { .. } => 5,
        MaterialOverrideError::NotFinite { .. } => 6,
        MaterialOverrideError::NilTexture { .. } => 7,
        MaterialOverrideError::TooManyOverrides => 8,
    }
}
