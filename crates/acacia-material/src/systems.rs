use std::collections::HashSet;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D, RenderLayers};
use acacia_gpu::{
    BindGroupHandle, BindGroupStore, BufferStore, FrameUploadBatch, GpuDevice, SamplerCache,
    Tex2DRegistry, TextureStore,
};
use acacia_render::camera::{CameraClearMode, CameraRenderType, CameraViewport, CurrentRenderView};
use acacia_render3d::components::{
    BillboardQuadGpuMesh, BillboardRenderer, MeshFilter3D, MeshRenderer3D,
};
use acacia_render3d::gpu_mesh::GpuMesh;
use acacia_render3d::visibility::{VisibilityBitset3D, bounding_sphere, render_bounding_sphere};
use acacia_render3d::{
    Camera3D, CameraOverlayStack, ExclusiveCamera3D, IndirectDrawBuffer, InstanceBuffer,
    LodCrossfade, LodIndex, MaterialId, MeshGpuStore, MeshVertexOverrideStore, SkinnedMeshGpuStore,
    SkinnedMeshRenderer3D,
};
use glam::{Mat4, Vec2, Vec3};

use crate::camera_uniforms::{CameraUniformBuffer, CameraUniforms};
use crate::draw::{
    AuthoredDrawCommand, DefaultMaterialBindGroups, DrawCommand, DrawLists, MaterialBindGroupStore,
    MaterialPassBindGroups, ModelBindGroupStore, ModelBindGroupUpdateResources,
};
use crate::instance_gpu_buffer::InstanceGpuBuffer;
use crate::material::{AlphaMode, MaterialPassMask, MaterialPipelineKind, MaterialStore};
use crate::project_material::{
    AuthoredMaterialGpuStore, AuthoredMaterialPipelines, AuthoredMaterialStore,
};
use crate::sort_key::SortKey;
use crate::unlit::UnlitPipelineRes;

mod camera_collection;
mod camera_jobs;
mod camera_preparation;
mod draw_collection;
mod draw_preparation;
mod frame_plan;
mod material_assets;
mod probe_capture;
pub(crate) use probe_capture::{
    ProbeFace, plan_probe_face, render_probe_face, with_probe_capture_state,
};
mod static_instance_draws;

pub(crate) use static_instance_draws::prepare_static_instance_layout;
use static_instance_draws::{StaticDrawResources, collect_static_instance_draws};

use camera_collection::collect_draw_lists_for_camera;
use camera_jobs::*;
use camera_preparation::*;
use draw_preparation::*;

pub use camera_preparation::upload_output_camera_uniforms;
pub use draw_collection::{collect_draw_lists, prepare_camera_uniforms};
pub use material_assets::sync_referenced_material_assets;

pub(crate) fn warm_outputs(
    world: &acacia_ecs::World,
) -> Vec<acacia_render::RenderOutputDescriptor> {
    let mut outputs = Vec::new();
    world.query_each::<(Entity, &Camera3D), acacia_ecs::IncludeInactive, ()>(
        |(_, (entity, camera))| {
            let transform = world
                .get_component::<GlobalTransform3D>(entity)
                .map(|transform| *transform)
                .unwrap_or_default();
            let view =
                acacia_render3d::current_render_view_from_camera3d(entity, camera, &transform);
            let job = CameraRenderJob {
                entity,
                camera: camera.clone(),
                transform,
                settings: camera_settings(world, entity, camera),
                is_main: true,
            };
            outputs.push(job.render_output(Some(view)));
        },
    );
    if outputs.is_empty() {
        outputs.push(active_camera_settings(world).render_output(None, true, None));
    }
    outputs
}

/// `Render` system for compositions with 3D: renders each Camera3D job, and
/// the jobs of the camera kind [`acacia_render::InterleavedCameraJobs`]
/// renders among them, or the pipeline once with the active camera's
/// settings when there is no Camera3D job.
pub fn render3d_pipeline_system(world: &mut acacia_ecs::World) {
    acacia_render::drive_render_pipeline(world, frame_plan::prepare, frame_plan::render);
}

#[cfg(test)]
#[path = "tests/systems/camera_job_tests/mod.rs"]
mod camera_job_tests;
#[cfg(test)]
#[path = "tests/systems/camera_renderer_tests/mod.rs"]
mod camera_renderer_tests;
#[cfg(test)]
#[path = "tests/systems/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/systems/camera_zone_tests.rs"]
mod camera_zone_tests;
