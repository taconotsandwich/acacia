mod auto_exposure;
#[cfg(feature = "acacia-cloth")]
mod cloth_output;
#[cfg(any(feature = "acacia-animation3d", feature = "acacia-cloth"))]
#[path = "mesh_deform/harness.rs"]
mod deform_harness;
mod emission;
#[path = "../../../acacia-shader-test-support/src/fixtures/lighting.rs"]
mod lighting;
#[cfg(feature = "acacia-animation3d")]
mod mesh_deform;
mod motion_blur;
mod motion_vectors;
mod pipeline_cache;
#[path = "../../../acacia-shader-test-support/src/fixtures/readback.rs"]
mod readback;
mod render3d_billboards;
mod render3d_bindings;
mod render3d_instanced_mesh;
mod render3d_lights;
mod render3d_material_overrides;
mod render3d_opaque_batches;
mod render3d_runtime_mesh;
mod render3d_transparent;
mod render3d_view_cull;
mod scene_fixture;
mod static_instances;
mod temporal_aa;
mod temporal_views;
#[path = "../../../acacia-shader-test-support/src/fixtures/uniform_sky.rs"]
mod uniform_sky;
mod volumetric_fog;
