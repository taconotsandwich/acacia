//! One render job per active `Camera2D`, ordered as `Camera3D` jobs are:
//! lowest priority first, so the active camera renders last.

use acacia_core::Entity;
use acacia_ecs::{Active, World, WorldTransform2D};
use acacia_render::{
    CameraClearMode, CameraRenderers, CameraSourceKind, CameraViewport, CurrentRenderView, KindCameras, RenderFrame,
    RenderOutputDescriptor,
};

use crate::camera_selection::{
    ExclusiveCamera2D, Render2DView, RenderCamera2D, camera2d_job, compare_camera2d_candidates, render_2d_view,
};
use crate::camera2d::{Camera2D, PixelsPerUnit, camera_2d_target_size, resolve_camera_2d_projection};
use crate::frame_prep::{PreparedRender2DView, SpritePreparedFrame, prepare_sprite_frame};
use crate::gpu_table::SpriteGpuTable;
use crate::render_feature::{PrepareRenderDraws2D, RenderDrawRegistry2D};
use crate::view_uniform::{prepare_sprite_view_uniform, prepare_world_sprite_view_uniform, sprite_view_data};

/// Every active `Camera2D` with a transform that an [`ExclusiveCamera2D`]
/// admits, in render order.
pub fn camera_2d_render_jobs(world: &World) -> Vec<RenderCamera2D> {
    let exclusive = ExclusiveCamera2D::of(world);
    let mut jobs = Vec::new();
    world.query_each::<(Entity, &Camera2D, &WorldTransform2D), Active, ()>(|(entity, camera, transform)| {
        if ExclusiveCamera2D::admits(exclusive.as_ref(), entity)
            && acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture()).is_ready()
        {
            jobs.push(RenderCamera2D {
                entity,
                camera: *camera,
                transform: *transform,
            });
        }
    });
    jobs.sort_by(|left, right| compare_camera2d_candidates(left.entity, &left.camera, right.entity, &right.camera));
    jobs
}

/// 2D has no skybox, so a `Skybox` camera clears with its background.
pub(crate) fn camera2d_clears_color(camera: &Camera2D) -> bool {
    matches!(camera.clear_mode(), CameraClearMode::SolidColor | CameraClearMode::Sky)
}

pub(crate) fn camera2d_render_output(
    world: &World,
    camera: &RenderCamera2D,
    is_main: bool,
    first_on_target: bool,
    view: CurrentRenderView,
) -> RenderOutputDescriptor {
    let clears_color = camera2d_clears_color(&camera.camera);
    let clear_mode = match camera.camera.clear_mode() {
        CameraClearMode::Sky => CameraClearMode::SolidColor,
        mode => mode,
    };
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    let target_size = camera_2d_target_size(world, &camera.camera);
    let proj = resolve_camera_2d_projection(&camera.camera, camera.transform.position(), &target_size, &ppu);
    let letterboxed = proj.active_pixels != proj.base_pixels;
    let custom_framing = proj.render_extent.is_some() || letterboxed;
    // The first camera on a target clears all of it, so pixels no camera
    // covers hold its background rather than the previous frame.
    let viewport = if !custom_framing && clears_color && first_on_target {
        CameraViewport::FULL
    } else {
        proj.active_viewport
    };
    let [r, g, b, a] = camera.camera.background_color;
    let (zone_query, zone_anchor) = resolve_camera2d_zone_query(world, camera);
    let upscale_filter = if proj.render_extent.is_some() {
        crate::camera2d::to_output_upscale_filter(camera.camera.upscale_filter())
    } else {
        acacia_render::engine::OutputUpscaleFilter::Linear
    };
    RenderOutputDescriptor::new(Some(camera.entity), Some(view))
        .with_is_main_camera(is_main)
        .with_viewport(viewport)
        .with_viewport_pixels(letterboxed.then_some(proj.active_pixels))
        .with_clears_target(custom_framing && clears_color && first_on_target)
        .with_render_extent(proj.render_extent)
        .with_upscale_filter(upscale_filter)
        .with_upscale_source_uv(proj.upscale_source_uv)
        .with_clear_mode(clear_mode)
        .with_color_clear(clears_color.then_some(acacia_rhi::Color {
            r: r as f64,
            g: g as f64,
            b: b as f64,
            a: a as f64,
        }))
        .with_clear_depth(clear_mode != CameraClearMode::DontClear)
        .with_environment_effects(acacia_render::camera::EnvironmentEffects::NONE)
        .with_target_texture(camera2d_target(world, &camera.camera))
        .with_renderer(camera.camera.renderer.asset())
        .with_kind(Some(CameraSourceKind::Camera2D))
        .with_culling_mask(camera.camera.culling_mask())
        .with_zone_query(zone_query)
        .with_zone_anchor(zone_anchor)
}

/// The render texture `camera` draws into, `None` for the frame target.
fn camera2d_target(world: &World, camera: &Camera2D) -> Option<u64> {
    acacia_render::render_texture_asset::resolve_camera_target(world, camera.target_texture()).handle_bits()
}

fn resolve_camera2d_zone_query(
    world: &World,
    camera: &RenderCamera2D,
) -> (Option<acacia_zone::ZoneQuery>, Option<Entity>) {
    let layers = acacia_zone::ZoneLayerMask::new(camera.camera.zone_layers);
    if let Some(anchor) = camera.camera.zone_anchor {
        if let Some(anchor_tx) = world.query_one::<&WorldTransform2D, Active, ()>(anchor) {
            let pos = anchor_tx.get().position();
            match acacia_zone::engine::query_zones_2d(world, pos, layers) {
                Ok(query) => return (Some(acacia_zone::ZoneQuery::Query2D(query)), Some(anchor)),
                Err(error) => {
                    tracing::warn!(
                        target: "acacia_render2d",
                        camera = ?camera.entity,
                        anchor = ?anchor,
                        %error,
                        "camera2d zone anchor has invalid transform position; falling back to camera transform"
                    );
                }
            }
        } else {
            tracing::warn!(
                target: "acacia_render2d",
                camera = ?camera.entity,
                anchor = ?anchor,
                "camera2d zone anchor missing/inactive or without WorldTransform2D; \
                 falling back to camera transform"
            );
        }
    }
    match acacia_zone::engine::query_zones_2d(world, camera.transform.position(), layers) {
        Ok(query) => (Some(acacia_zone::ZoneQuery::Query2D(query)), None),
        Err(error) => {
            tracing::warn!(
                target: "acacia_render2d",
                camera = ?camera.entity,
                %error,
                "camera2d transform position is invalid for zone query"
            );
            (None, None)
        }
    }
}

/// Prepare the view, sprites and contributed draws for `camera`, replacing
/// what `PreRender` prepared for the active camera.
pub fn prepare_camera_2d_job(world: &mut World, camera: &RenderCamera2D) {
    crate::parallax::prepare_parallax_for_camera_2d(world, camera);
    prepare_sprite_view_uniform(world, Some(camera));
    prepare_sprite_frame(world, Some(&Render2DView::Camera2D(*camera)), false);
    let hooks: Vec<PrepareRenderDraws2D> = world
        .get_resource::<RenderDrawRegistry2D>()
        .map(|registry| {
            registry
                .iter()
                .filter_map(|contributor| contributor.prepare())
                .collect()
        })
        .unwrap_or_default();
    for prepare in hooks {
        prepare(world, camera);
    }
}

/// Prepare what the 2D layer draws in the output being rendered, unless it
/// was last prepared for the same view, and count its sprites among the
/// frame total. Registered as a [`acacia_render::PrepareRenderOutput`].
pub(crate) fn prepare_render2d_output(world: &mut World) {
    let Some(view) = render_2d_view(world) else {
        return;
    };
    #[cfg(feature = "lighting-2d")]
    match view {
        Render2DView::Camera2D(camera) => crate::light2d_viewport::prepare_light2d_output(world, &camera),
        Render2DView::World3D { .. } => acacia_light2d::frame_prep::prepare_lights_2d(world, None),
    }
    let capture = crate::camera2d::pixel_perfect::output_is_capture(world);
    let prepared = world
        .get_resource::<PreparedRender2DView>()
        .is_some_and(|prepared| prepared.0 == Some((view, capture)));
    if !prepared {
        match view {
            Render2DView::Camera2D(camera) => prepare_camera_2d_job(world, &camera),
            Render2DView::World3D { view_projection, .. } => {
                crate::parallax::prepare_parallax_for_world_3d(world);
                prepare_world_sprite_view_uniform(world, view_projection);
                prepare_sprite_frame(world, Some(&view), false);
            }
        }
    }
    let culling_mask = crate::frame_prep::view_culling_mask(Some(&view));
    let live_sprites = world
        .get_resource::<SpriteGpuTable>()
        .map_or(0, |table| table.live_count_for_mask(culling_mask));
    if let Some(mut frame) = world.get_resource_mut::<SpritePreparedFrame>() {
        frame.frame_sprites += live_sprites;
    }
}

/// Render each active `Camera2D` as its own job in every frame: register
/// the kind's cameras with [`CameraRenderers`].
pub(crate) fn register_camera2d_jobs(world: &mut World) {
    if world.get_resource::<CameraRenderers>().is_none() {
        world.insert_resource(CameraRenderers::default());
    }
    world.resource_mut::<CameraRenderers>().register_kind_cameras(
        CameraSourceKind::Camera2D,
        KindCameras::new(camera2d_cameras, render_camera2d),
    );
    world
        .resource_mut::<CameraRenderers>()
        .register_kind_culler(CameraSourceKind::Camera2D, crate::render_feature::cull_2d_entities);
}

/// Each `Camera2D` job's output and priority, in render order; the last is
/// the main camera's.
fn camera2d_cameras(world: &World) -> Vec<(i32, RenderOutputDescriptor)> {
    let jobs = camera_2d_render_jobs(world);
    let last = jobs.len().saturating_sub(1);
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    jobs.iter()
        .enumerate()
        .map(|(index, job)| {
            let size = camera_2d_target_size(world, &job.camera);
            let target = camera2d_target(world, &job.camera);
            let (view, _) = sprite_view_data(job, &size, &ppu, target);
            let output = camera2d_render_output(world, job, index == last, false, view);
            (job.camera.priority, output)
        })
        .collect()
}

/// Render the job of the `Camera2D` `output` renders, as the camera is now.
fn render_camera2d(world: &mut World, frame: &mut RenderFrame<'_>, output: RenderOutputDescriptor) {
    if let Some(job) = output.camera_entity().and_then(|entity| camera2d_job(world, entity)) {
        render_camera2d_job(world, frame, &job, output.is_main_camera());
    }
}

/// Render `job`, clearing all of its target when it is the first output
/// there.
fn render_camera2d_job(world: &mut World, frame: &mut RenderFrame<'_>, job: &RenderCamera2D, is_main: bool) {
    let target = camera2d_target(world, &job.camera);
    let first_on_target = !frame.has_drawn(target);
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    let size = camera_2d_target_size(world, &job.camera);
    let (view, _) = sprite_view_data(job, &size, &ppu, target);
    frame.render_output(
        world,
        camera2d_render_output(world, job, is_main, first_on_target, view),
    );
}

#[cfg(test)]
#[path = "tests/camera_jobs/mod.rs"]
mod tests;
