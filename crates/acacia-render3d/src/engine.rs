//! Engine-facing 3D camera, morph, exposure, and cloud helpers that sit
//! outside the game script API.

use std::sync::Arc;

use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_render::camera::AcaciaRenderer3DId;

use crate::camera_lens::CameraLens;
use crate::camera3d::Camera3D;
use crate::components::{MeshFilter, MeshRenderer};
use crate::environment_passes::CloudQuality;
use crate::exposure::ExposureMetering;
use crate::global_illumination::GlobalIllumination;
use crate::runtime_mesh::{RuntimeMeshHandle, RuntimeMeshRegistry};
use crate::skinned_mesh::{MorphTargetSet, MorphWeight, SkinnedMeshRenderer};

pub use crate::mesh_ref::{
    MeshRefParts, MeshRefWireError, mesh_ref_from_parts, mesh_ref_from_wire, mesh_ref_parts, mesh_ref_to_wire,
};

/// Read the authored renderer asset id of `camera`.
pub const fn camera_3d_renderer(camera: &Camera3D) -> AcaciaRenderer3DId {
    camera.renderer
}

/// Replace the authored renderer asset id of `camera`.
pub fn set_camera_3d_renderer(camera: &mut Camera3D, renderer: AcaciaRenderer3DId) {
    camera.renderer = renderer;
}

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

mod material_overrides;

pub use material_overrides::{
    MAX_MATERIAL_OVERRIDES, MaterialBindingLayouts, MaterialOverrideEntry, MaterialOverrideIndex,
    MaterialOverrideRemovals, MaterialOverrideValue, MaterialOverrideWrite, MaterialOverridesState, PropertyCheck,
    apply_clear, apply_clear_all, apply_set, bind_material_overrides, check_set_texture, check_set_uniform,
    install_material_overrides, material_property_key_bits, material_property_key_from_bits, override_value,
    property_check, renderer_material, reserve_entries, world_renderer_material,
};
