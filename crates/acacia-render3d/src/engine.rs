//! Engine-facing 3D camera, morph, exposure, and cloud helpers that sit
//! outside the game script API.

use std::sync::Arc;

use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_render::camera::AcaciaRenderer3DId;

use crate::camera_lens::CameraLens;
use crate::camera3d::Camera3D;
use crate::components::MeshFilter;
use crate::environment_passes::CloudQuality;
use crate::exposure::ExposureMetering;
use crate::skinned_mesh::{MorphTargetSet, MorphWeight, SkinnedMeshRenderer};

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

/// Mutable access to `filter`'s derived LOD mesh list for hydration and LOD bridging.
pub fn mesh_filter_lod_meshes_mut(filter: &mut MeshFilter) -> &mut Vec<Handle<Mesh>> {
    &mut filter.lod_meshes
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
