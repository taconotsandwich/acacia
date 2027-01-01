use super::*;
use acacia_core::engine::ToGlam;
use acacia_light3d::shadow::ShadowAtlasLayout;
use acacia_render::frustum_corners_world;
use acacia_render::{CurrentRenderView, RenderViewSpace};

#[derive(Clone, Copy)]
pub(super) struct ShadowFrameSetup {
    pub cascade_count: u32,
    pub cascade_resolution: u32,
    pub layout: ShadowAtlasLayout,
    pub cascade_array: bool,
}

pub(crate) fn prepare_shadow_output(world: &mut World) {
    let Some(setup) = world
        .get_resource::<ShadowDepthPipelineRes>()
        .and_then(|pipeline| pipeline.prepared_frame)
    else {
        return;
    };
    let Some(config) = output_shadow_config(world) else {
        return;
    };
    if world.get_resource::<ShadowState>().is_none()
        || world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<FrameUploadBatch>().is_none()
    {
        return;
    }
    let camera = world
        .get_resource::<CurrentRenderView>()
        .filter(|view| view.space == RenderViewSpace::World3D)
        .and_then(|view| {
            let (entity, camera, _) = acacia_render3d::render_camera_3d(world)?;
            (Some(entity) == view.entity).then_some((camera, view.view_projection))
        });
    let mut state = world.remove_resource::<ShadowState>().unwrap();
    state.cascades.clear();
    if let Some((camera, view_projection)) = camera {
        fit_cascades(&mut state, &config, setup, &camera, view_projection);
    }
    world.insert_resource(state);
    upload_current_state(world, &config);
}

pub(crate) fn restore_cascades(world: &mut World, cascades: Vec<CascadeData>) {
    if let Some(mut state) = world.get_resource_mut::<ShadowState>() {
        state.cascades = cascades;
    }
    if let Some(config) = output_shadow_config(world) {
        upload_current_state(world, &config);
    }
}

/// Upload the shadow uniforms of the world's shadow state for the current
/// output, drawn with `config`, the output's shadow configuration.
fn upload_current_state(world: &mut World, config: &ShadowConfig) {
    let Some(setup) = world
        .get_resource::<ShadowDepthPipelineRes>()
        .and_then(|pipeline| pipeline.prepared_frame)
    else {
        return;
    };
    if world.get_resource::<ShadowState>().is_none()
        || world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<FrameUploadBatch>().is_none()
    {
        return;
    }
    let mut pipeline = world.remove_resource::<ShadowDepthPipelineRes>().unwrap();
    let mut uploads = world.remove_resource::<FrameUploadBatch>().unwrap();
    {
        let state = world.resource::<ShadowState>();
        let buffers = world.resource::<BufferStore>();
        let gpu = world.resource::<GpuDevice>();
        pipeline.upload_shadow_uniforms(&mut uploads, &buffers, &state, config, setup.cascade_array);
        uploads.submit(&gpu).expect("validated per-output shadow uploads");
    }
    world.insert_resource(pipeline);
    world.insert_resource(uploads);
}

fn fit_cascades(
    state: &mut ShadowState,
    config: &ShadowConfig,
    setup: ShadowFrameSetup,
    camera: &Camera3D,
    view_projection: Mat4,
) {
    if setup.cascade_count == 0 {
        return;
    }
    let near = camera.lens().near_clip;
    let far = camera.lens().far_clip.min(config.max_distance).max(near + 0.001);
    let splits = compute_cascade_splits(near, far, setup.cascade_count, config.cascade_split_lambda);
    let projection = camera.projection_matrix().to_glam();
    let inverse = view_projection.inverse();
    for i in 0..setup.cascade_count as usize {
        let corners = frustum_corners_world(
            inverse,
            view_depth_to_ndc(splits[i], projection),
            view_depth_to_ndc(splits[i + 1], projection),
            glam::Vec2::ZERO,
        );
        let (viewport, uv_rect) = if setup.cascade_array {
            (
                [0, 0, setup.cascade_resolution, setup.cascade_resolution],
                [0.0, 0.0, 1.0, 1.0],
            )
        } else {
            (
                shadow_tile_viewport(setup.layout, i as u32),
                shadow_tile_uv_rect(setup.layout, i as u32),
            )
        };
        state.cascades.push(CascadeData {
            view_proj: compute_cascade_view_proj(state.light_direction, &corners, viewport[2]),
            split_depth: splits[i + 1],
            viewport,
            uv_rect,
        });
    }
}

pub(super) fn view_depth_to_ndc(depth: f32, projection: Mat4) -> f32 {
    let clip = projection * Vec4::new(0.0, 0.0, -depth, 1.0);
    clip.z / clip.w
}
