use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D, Layers};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, SamplerCache, Tex2DRegistry, TextureStore,
};
use acacia_render::camera::{
    Camera3D, CameraClearMode, CameraOverlayStack, CameraRenderType, CameraViewport,
    CameraViewportPixels, CurrentRenderCameraOutput, RenderViewSpace,
};
use acacia_render::components::{
    BillboardQuadGpuMesh, BillboardRenderer, MeshFilter, MeshRenderer,
};
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::visibility::{bounding_sphere, VisibilityBitset};
use acacia_render::{
    IndirectDrawBuffer, InstanceBuffer, LodCrossfade, LodIndex, MaterialId, MeshGpuStore,
    MeshVertexOverrideStore, SkinnedMeshGpuStore, SkinnedMeshRenderer,
};
use glam::{Mat4, Vec2, Vec3};

use crate::camera_uniforms::{CameraUniformBuffer, CameraUniforms};
use crate::draw::{
    DefaultMaterialBindGroups, DrawCommand, DrawLists, MaterialBindGroupStore,
    MaterialPassBindGroups, ModelBindGroupStore,
};
use crate::material::{AlphaMode, MaterialPassMask, MaterialPipelineKind, MaterialStore};
use crate::sort_key::SortKey;
use crate::unlit::UnlitPipelineRes;

mod camera_collection;
mod camera_jobs;
mod camera_render;
mod draw_collection;
mod draw_preparation;
mod material_assets;

use camera_collection::collect_draw_lists_for_camera;
use camera_jobs::*;
use camera_render::*;
use draw_preparation::*;

pub use draw_collection::{collect_draw_lists, prepare_camera_uniforms};
pub use material_assets::sync_referenced_material_assets;

/// Exclusive system that runs in Phase::Render. Clears the render graph,
/// builds it from the pipeline's active features, then compiles and executes.
///
/// This replaces per-plugin render-phase systems. All rendering work is now
/// expressed as RenderFeature instances added to the RenderPipeline resource.
pub fn render_pipeline_system(world: &mut acacia_ecs::World) {
    use acacia_render::frame_target::FrameTarget;
    use acacia_render::graph::RenderGraph;
    use acacia_render::pipeline::RenderPipeline;
    use acacia_render::RenderTargetSettings;

    let has_gpu = world.get_resource::<GpuDevice>().is_some();
    let has_graph = world.get_resource::<RenderGraph>().is_some();
    let has_pipeline = world.get_resource::<RenderPipeline>().is_some();
    let frame_target = world.get_resource::<FrameTarget>().cloned();

    if !has_gpu || !has_graph || !has_pipeline || frame_target.is_none() {
        return;
    }
    let frame_target = frame_target.unwrap();
    let target_settings = world
        .get_resource::<RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    {
        let pipeline = world.resource::<RenderPipeline>();
        if let Err(errors) = pipeline.validate() {
            for error in errors {
                tracing::error!("render pipeline validation failed: {error}");
            }
            return;
        }
    }

    // Build the graph from features. We must temporarily remove resources to
    // avoid borrow conflicts (RenderPipeline::build_graph needs &World but
    // we also need &mut RenderGraph).
    let mut graph = world.remove_resource::<RenderGraph>().unwrap();

    let jobs = camera_render_jobs(world);
    if jobs.is_empty() {
        let camera_settings = active_camera_settings(world);
        render_one_camera_output(
            world,
            &mut graph,
            &frame_target,
            &target_settings,
            camera_settings,
            acacia_render::CurrentRenderCamera {
                entity: None,
                is_main: true,
                target_texture: camera_settings.target_texture,
            },
            None,
        );
    } else {
        for job in jobs {
            prepare_camera_render_job(world, &job);
            let current_view = acacia_render::CurrentRenderView::from_camera3d(
                job.entity,
                &job.camera,
                &job.transform,
            );
            render_one_camera_output(
                world,
                &mut graph,
                &frame_target,
                &target_settings,
                job.settings,
                acacia_render::CurrentRenderCamera {
                    entity: Some(job.entity),
                    is_main: job.is_main,
                    target_texture: job.settings.target_texture,
                },
                Some(current_view),
            );
        }
    }

    world.insert_resource(graph);
}

#[cfg(test)]
mod camera_job_tests;
#[cfg(test)]
mod tests;
