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
use acacia_render3d::visibility::{bounding_sphere, VisibilityBitset3D};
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
mod material_assets;
mod probe_capture;
pub(crate) use probe_capture::{render_probe_face, with_probe_capture_state};
mod static_instance_draws;

pub(crate) use static_instance_draws::prepare_static_instance_layout;
use static_instance_draws::{collect_static_instance_draws, StaticDrawResources};

use camera_collection::collect_draw_lists_for_camera;
use camera_jobs::*;
use camera_preparation::*;
use draw_preparation::*;

pub use camera_preparation::upload_output_camera_uniforms;
pub use draw_collection::{collect_draw_lists, prepare_camera_uniforms};
pub use material_assets::sync_referenced_material_assets;

/// `Render` system for compositions with 3D: renders each Camera3D job, and
/// the jobs of the camera kind [`acacia_render::InterleavedCameraJobs`]
/// renders among them, or the pipeline once with the active camera's
/// settings when there is no Camera3D job.
pub fn render3d_pipeline_system(world: &mut acacia_ecs::World) {
    acacia_render::drive_render_pipeline(world, |world, frame| {
        let interleaved = world
            .get_resource::<acacia_render::InterleavedCameraJobs>()
            .map(|jobs| *jobs);
        let jobs = camera_render_jobs(world);
        let default_output = jobs
            .is_empty()
            .then(|| active_camera_settings(world).render_output(None, true, None));
        let others = interleaved
            .map(|interleaved| (interleaved.cameras)(world))
            .unwrap_or_default();
        let jobs = frame_jobs(jobs, others);
        let planned = jobs.iter().filter_map(|job| match (job, interleaved) {
            (FrameJob::Camera3D(job), _) => {
                Some(acacia_render::PlannedOutput::from(&job.render_output(None)))
            }
            (FrameJob::Interleaved(entity), Some(interleaved)) => {
                (interleaved.plan)(world, *entity)
            }
            (FrameJob::Interleaved(_), None) => None,
        });
        frame.plan(
            world,
            default_output
                .iter()
                .map(acacia_render::PlannedOutput::from)
                .chain(planned),
        );

        crate::reflections::realtime::capture(world, frame);

        if let Some(output) = default_output {
            frame.render_output(world, output);
        }
        for job in jobs {
            match (job, interleaved) {
                (FrameJob::Camera3D(job), _) => {
                    prepare_camera_render_job(world, &job);
                    let current_view = acacia_render3d::current_render_view_from_camera3d(
                        job.entity,
                        &job.camera,
                        &job.transform,
                    );
                    frame.render_output(world, job.render_output(Some(current_view)));
                }
                (FrameJob::Interleaved(entity), Some(interleaved)) => {
                    (interleaved.render)(world, frame, entity);
                }
                (FrameJob::Interleaved(_), None) => {}
            }
        }
    });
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
