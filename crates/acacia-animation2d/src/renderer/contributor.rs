//! [`RenderDrawContributor2D`] and [`SkeletonRenderPlugin2D`] integrating 2D
//! skeletal draws into `acacia-render2d`'s shared painter pass without adding a
//! second render pass or computing a separate camera matrix.

use acacia_app::{App, Plugin};
use acacia_ecs::{Phase, World};
use acacia_gpu::api::RenderPass;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_render2d::{
    RenderCamera2D, RenderDraw2D, RenderDrawContributor2D, RenderDrawRegistry2D, RenderPassTarget2D, SpriteViewBuffer,
};
use acacia_rhi::IndexFormat;
use acacia_shader::ShaderVariantCache;

use crate::renderer::batch::{
    SkeletonBatchScratch2D, SkeletonPreparedFrame2D, prepare_skeleton_frame_2d, prepare_skeleton_frame_system,
};
use crate::renderer::pipeline::SkeletonPipelineKey2D;
use crate::renderer::resources::{
    SkeletonGpuFrame2D, SkeletonRenderResources2D, SkeletonTextureCache2D, prepare_skeleton_render_resources_system,
    upload_skeleton_gpu_frame_system,
};

/// Stable contributor identifier registered in [`RenderDrawRegistry2D`].
pub const SKELETON2D_DRAW_CONTRIBUTOR_ID: &str = "acacia::skeleton2d";

/// Static contributor callbacks handing 2D skeletal draws to `AcaciaSpritesFeature`.
pub const SKELETON2D_DRAW_CONTRIBUTOR: RenderDrawContributor2D = RenderDrawContributor2D::new(
    SKELETON2D_DRAW_CONTRIBUTOR_ID,
    collect_skeleton_draws,
    submit_skeleton_draw,
)
.with_prepare(prepare_skeleton_camera_job);

fn prepare_skeleton_camera_job(world: &mut World, camera: &RenderCamera2D) {
    prepare_skeleton_frame_2d(world, Some(camera));
    upload_skeleton_gpu_frame_system(world);
}

fn collect_skeleton_draws(world: &World, output: &mut Vec<RenderDraw2D>) {
    let Some(gpu_frame) = world.get_resource::<SkeletonGpuFrame2D>() else {
        return;
    };
    for (idx, draw) in gpu_frame.draws.iter().enumerate() {
        output.push(RenderDraw2D::new(draw.sort_key, idx).with_entity(draw.entity));
    }
}

fn submit_skeleton_draw(
    world: &World,
    pass: &mut RenderPass<'_>,
    gpu: &GpuDevice,
    _textures: &TextureStore,
    item_index: usize,
    target: RenderPassTarget2D,
) {
    let Some(resources) = world.get_resource::<SkeletonRenderResources2D>() else {
        return;
    };
    let Some(view) = world.get_resource::<SpriteViewBuffer>() else {
        return;
    };
    let Some(gpu_frame) = world.get_resource::<SkeletonGpuFrame2D>() else {
        return;
    };
    let (Some(vb), Some(ib), Some(draw)) = (
        gpu_frame.vertex_buffer.as_ref(),
        gpu_frame.index_buffer.as_ref(),
        gpu_frame.draws.get(item_index),
    ) else {
        return;
    };
    let shaders = world.get_resource::<ShaderVariantCache>();
    let shaders = shaders.as_deref().map(|cache| &**cache.library());
    let key = SkeletonPipelineKey2D {
        target,
        blend_mode: draw.blend_mode,
        premultiplied_alpha: draw.premultiplied_alpha,
    };
    let Some(pipeline) = resources.pipeline_for(gpu, shaders, key) else {
        return;
    };

    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &view.bind_group, &[]);
    pass.set_bind_group(1, &draw.atlas_bind_group, &[]);
    if target.lit {
        pass.set_bind_group(2, &draw.normal_bind_group, &[]);
    }
    pass.set_vertex_buffer(0, vb.slice(..));
    pass.set_index_buffer(ib.slice(..), IndexFormat::Uint16);
    let end = draw.index_offset.saturating_add(draw.index_count);
    pass.draw_indexed(draw.index_offset..end, draw.base_vertex, 0..1);
}

/// Schedule set name for initializing or refreshing 2D skeletal render pipelines.
pub const PREPARE_SKELETON_RENDER_RESOURCES_2D_SET: &str = "PrepareSkeletonRenderResources2D";

/// Schedule set name for CPU deformation and clipping of 2D skeletal batches.
pub const PREPARE_SKELETON_FRAME_2D_SET: &str = "PrepareSkeletonFrame2D";

/// Schedule set name for uploading 2D skeletal vertex/index buffers and textures.
pub const UPLOAD_SKELETON_GPU_FRAME_2D_SET: &str = "UploadSkeletonGpuFrame2D";

/// Render-side plugin registering [`SKELETON2D_DRAW_CONTRIBUTOR`], `Phase::PreRender`
/// batching and GPU upload systems, and (with `lighting-2d`)
/// [`crate::renderer::sync_skeleton_shadow_caster_system`] before `"PrepareShadow2DFrame"`.
pub struct SkeletonRenderPlugin2D;

impl Plugin for SkeletonRenderPlugin2D {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<RenderDrawRegistry2D>().is_none() {
            app.add_resource(RenderDrawRegistry2D::new());
        }
        app.world
            .resource_mut::<RenderDrawRegistry2D>()
            .register(SKELETON2D_DRAW_CONTRIBUTOR);

        if app.world.get_resource::<SkeletonPreparedFrame2D>().is_none() {
            app.add_resource(SkeletonPreparedFrame2D::new());
        }
        if app.world.get_resource::<SkeletonBatchScratch2D>().is_none() {
            app.add_resource(SkeletonBatchScratch2D::default());
        }
        if app.world.get_resource::<SkeletonTextureCache2D>().is_none() {
            app.add_resource(SkeletonTextureCache2D::new());
        }
        if app.world.get_resource::<SkeletonGpuFrame2D>().is_none() {
            app.add_resource(SkeletonGpuFrame2D::new());
        }

        #[cfg(feature = "lighting-2d")]
        {
            use crate::renderer::shadow::{SYNC_SKELETON_SHADOW_CASTER_2D_SET, sync_skeleton_shadow_caster_system};
            use acacia_ecs::ScheduleNodeKey;
            let ns = u64::from_be_bytes(*b"ACSKSH2D");
            app.schedule.upsert_exclusive_system(
                Phase::PreRender,
                ScheduleNodeKey::new(ns, 1),
                SYNC_SKELETON_SHADOW_CASTER_2D_SET,
                sync_skeleton_shadow_caster_system,
            );
            app.schedule.configure_set_order(
                Phase::PreRender,
                SYNC_SKELETON_SHADOW_CASTER_2D_SET,
                "PrepareShadow2DFrame",
            );
        }

        app.add_exclusive_system_to_set(
            Phase::PreRender,
            PREPARE_SKELETON_RENDER_RESOURCES_2D_SET,
            prepare_skeleton_render_resources_system,
        );
        app.add_exclusive_system_to_set(
            Phase::PreRender,
            PREPARE_SKELETON_FRAME_2D_SET,
            prepare_skeleton_frame_system,
        );
        app.add_exclusive_system_to_set(
            Phase::PreRender,
            UPLOAD_SKELETON_GPU_FRAME_2D_SET,
            upload_skeleton_gpu_frame_system,
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            PREPARE_SKELETON_RENDER_RESOURCES_2D_SET,
            PREPARE_SKELETON_FRAME_2D_SET,
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            PREPARE_SKELETON_FRAME_2D_SET,
            UPLOAD_SKELETON_GPU_FRAME_2D_SET,
        );
    }
}
