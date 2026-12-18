//! One render job per active `Camera2D`, ordered as `Camera3D` jobs are:
//! lowest priority first, so the active camera renders last.

use acacia_core::Entity;
use acacia_ecs::{Active, World, WorldTransform2D};
use acacia_render::{
    AcaciaRenderPipelineFrame, CameraClearMode, CameraSourceKind, CameraViewport, CurrentRenderView, PlannedOutput,
    RenderOutputDescriptor, drive_render_pipeline,
};

use crate::camera_selection::{
    ExclusiveCamera2D, Render2DView, RenderCamera2D, camera2d_job, compare_camera2d_candidates, render_2d_view,
};
use crate::camera2d::{Camera2D, PixelsPerUnit, camera_2d_target_size};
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
            && acacia_render::render_texture_asset::render_texture_ready::<Camera2D>(world, entity)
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
    // The first camera on a target clears all of it, so pixels no camera
    // covers hold its background rather than the previous frame.
    let viewport = if clears_color && first_on_target {
        CameraViewport::FULL
    } else {
        camera.camera.viewport().sanitized()
    };
    let [r, g, b, a] = camera.camera.background_color;
    let planned = camera2d_planned_output(camera);
    let (zone_query, zone_anchor) = resolve_camera2d_zone_query(world, camera);
    RenderOutputDescriptor {
        camera_entity: planned.camera_entity,
        is_main_camera: is_main,
        viewport,
        clear_mode,
        color_clear: clears_color.then_some(acacia_rhi::Color {
            r: r as f64,
            g: g as f64,
            b: b as f64,
            a: a as f64,
        }),
        clear_depth: clear_mode != CameraClearMode::DontClear,
        draws_sky: false,
        environment_effects: acacia_render::camera::EnvironmentEffects::NONE,
        pre_exposure: 1.0,
        target_texture: planned.target_texture,
        view: Some(view),
        renderer: planned.renderer,
        kind: planned.kind,
        culling_mask: camera.camera.culling_mask,
        zone_query,
        zone_anchor,
        capture: false,
    }
}

fn resolve_camera2d_zone_query(
    world: &World,
    camera: &RenderCamera2D,
) -> (Option<acacia_zone::ZoneQuery>, Option<Entity>) {
    let layers = acacia_zone::ZoneLayerMask::new(camera.camera.zone_layers);
    if let Some(anchor) = camera.camera.zone_anchor {
        if let Some(anchor_tx) = world.query_one::<&WorldTransform2D, Active, ()>(anchor) {
            let pos = anchor_tx.get().position;
            match acacia_zone::Zones::query_2d(world, pos, layers) {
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
    match acacia_zone::Zones::query_2d(world, camera.transform.position, layers) {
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

/// The output `camera`'s job renders, as a frame plans it.
pub(crate) fn camera2d_planned_output(camera: &RenderCamera2D) -> PlannedOutput {
    PlannedOutput {
        camera_entity: Some(camera.entity),
        target_texture: (camera.camera.target_texture != 0).then_some(camera.camera.target_texture),
        viewport: camera.camera.viewport().sanitized(),
        renderer: camera.camera.renderer.asset(),
        kind: Some(CameraSourceKind::Camera2D),
        capture: false,
    }
}

/// Prepare the view, sprites and contributed draws for `camera`, replacing
/// what `PreRender` prepared for the active camera.
pub fn prepare_camera_2d_job(world: &mut World, camera: &RenderCamera2D) {
    crate::parallax::prepare_parallax(world, camera.transform.position);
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
    let prepared = world
        .get_resource::<PreparedRender2DView>()
        .is_some_and(|prepared| prepared.0 == Some(view));
    if !prepared {
        match view {
            Render2DView::Camera2D(camera) => prepare_camera_2d_job(world, &camera),
            Render2DView::World3D { view_projection, .. } => {
                crate::parallax::prepare_parallax(world, glam::Vec2::ZERO);
                prepare_world_sprite_view_uniform(world, view_projection);
                prepare_sprite_frame(world, Some(&view), false);
            }
        }
    }
    let culling_mask = crate::frame_prep::view_culling_mask(Some(&view));
    let live_sprites = world
        .get_resource::<SpriteGpuTable>()
        .map_or(0, |table| table.live_count_for_mask(culling_mask));
    if let Some(frame) = world.get_resource_mut::<SpritePreparedFrame>() {
        frame.frame_sprites += live_sprites;
    }
}

/// `Render` system for 2D compositions: renders each active `Camera2D` as its
/// own job, or the pipeline once with the default output when there is none.
pub fn render_2d_pipeline_system(world: &mut World) {
    acacia_zone::Zones::prepare(world);
    drive_render_pipeline(
        world,
        |_| Ok(()),
        |world, frame, ()| {
            let jobs = camera_2d_render_jobs(world);
            if jobs.is_empty() {
                frame.render_output(world, RenderOutputDescriptor::default());
                return;
            }
            frame.plan(world, jobs.iter().map(camera2d_planned_output));
            let last = jobs.len() - 1;
            for (index, job) in jobs.iter().enumerate() {
                render_camera2d_job(world, frame, job, index == last);
            }
        },
    );
}

/// The active `Camera2D`s and their priorities, in render order, for a
/// composition whose render system belongs to another camera kind.
pub(crate) fn interleaved_camera2d_jobs(world: &World) -> Vec<(Entity, i32)> {
    camera_2d_render_jobs(world)
        .into_iter()
        .map(|job| (job.entity, job.camera.priority))
        .collect()
}

/// The output `entity`'s job renders in another kind's frame.
pub(crate) fn plan_interleaved_camera2d(world: &World, entity: Entity) -> Option<PlannedOutput> {
    camera2d_job(world, entity).as_ref().map(camera2d_planned_output)
}

/// Render `entity`'s job in another kind's frame.
pub(crate) fn render_interleaved_camera2d(
    world: &mut World,
    frame: &mut AcaciaRenderPipelineFrame<'_>,
    entity: Entity,
) {
    if let Some(job) = camera2d_job(world, entity) {
        render_camera2d_job(world, frame, &job, false);
    }
}

/// Render `job`, clearing all of its target when it is the first output
/// there.
fn render_camera2d_job(
    world: &mut World,
    frame: &mut AcaciaRenderPipelineFrame<'_>,
    job: &RenderCamera2D,
    is_main: bool,
) {
    let target = (job.camera.target_texture != 0).then_some(job.camera.target_texture);
    let first_on_target = !frame.has_drawn(target);
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    let size = camera_2d_target_size(world, &job.camera);
    let (view, _) = sprite_view_data(job, &size, &ppu);
    frame.render_output(
        world,
        camera2d_render_output(world, job, is_main, first_on_target, view),
    );
}

#[cfg(test)]
#[path = "tests/camera_jobs/mod.rs"]
mod tests;
