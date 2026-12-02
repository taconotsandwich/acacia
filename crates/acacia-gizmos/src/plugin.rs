#[cfg(not(feature = "server"))]
use acacia_app::Time;
use acacia_app::{App, Plugin};
#[cfg(all(not(feature = "server"), any(feature = "dimension-2d", feature = "dimension-3d")))]
use acacia_ecs::Active;
#[cfg(not(feature = "server"))]
use acacia_ecs::{Phase, World};

#[cfg(all(not(feature = "server"), feature = "dimension-2d"))]
use crate::asset::affine2_to_mat4;
#[cfg(not(feature = "server"))]
use crate::asset::{GizmoRenderer2D, GizmoRenderer3D};
#[cfg(not(feature = "server"))]
use crate::config::GizmoConfigStore;
#[cfg(not(feature = "server"))]
use crate::gizmos2d::Gizmos2D;
#[cfg(not(feature = "server"))]
use crate::gizmos3d::Gizmos3D;
#[cfg(not(feature = "server"))]
use crate::stream::GizmoRenderFrame;

/// Schedule set label for the `Phase::PreRender` gizmo collection system.
pub const COLLECT_GIZMOS_SET: &str = "CollectGizmos";
/// Schedule set label for the `Phase::PostRender` gizmo advance/clear system.
pub const ADVANCE_GIZMOS_SET: &str = "AdvanceGizmos";

#[cfg(not(feature = "server"))]
struct GizmosPluginInstalled;

#[cfg(not(feature = "server"))]
impl acacia_ecs::Resource for GizmosPluginInstalled {}

/// Installs [`GizmoConfigStore`], [`Gizmos2D`], [`Gizmos3D`], and [`GizmoRenderFrame`],
/// collecting primitives in `Phase::PreRender` and ticking timed draws in `Phase::PostRender`.
///
/// Installation is idempotent and becomes a zero-overhead no-op under the `server` feature.
#[derive(Clone, Copy, Debug, Default)]
pub struct GizmosPlugin;

impl Plugin for GizmosPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(feature = "server")]
        let _ = app;

        #[cfg(not(feature = "server"))]
        {
            if app.world.get_resource::<GizmosPluginInstalled>().is_some() {
                return;
            }
            app.add_resource(GizmosPluginInstalled);
            if app.world.get_resource::<GizmoConfigStore>().is_none() {
                app.add_resource(GizmoConfigStore::default());
            }
            if app.world.get_resource::<Gizmos2D>().is_none() {
                app.add_resource(Gizmos2D::default());
            }
            if app.world.get_resource::<Gizmos3D>().is_none() {
                app.add_resource(Gizmos3D::default());
            }
            if app.world.get_resource::<GizmoRenderFrame>().is_none() {
                app.add_resource(GizmoRenderFrame::default());
            }
            app.world.register_component::<GizmoRenderer2D>("GizmoRenderer2D");
            app.world.register_component::<GizmoRenderer3D>("GizmoRenderer3D");
            app.add_exclusive_system_to_set(Phase::PreRender, COLLECT_GIZMOS_SET, collect_gizmos_system);
            app.add_exclusive_system_to_set(Phase::PostRender, ADVANCE_GIZMOS_SET, advance_gizmos_system);
            app.schedule
                .configure_set_order(Phase::PreRender, "PropagateTransforms", COLLECT_GIZMOS_SET);
        }
    }
}

#[cfg(not(feature = "server"))]
fn collect_gizmos_system(world: &mut World) {
    let config = world
        .get_resource::<GizmoConfigStore>()
        .as_deref()
        .cloned()
        .unwrap_or_default();
    let mut frame = world.remove_resource::<GizmoRenderFrame>().unwrap_or_default();
    frame.clear();

    if config.is_enabled() {
        if let Some(g2) = world.get_resource::<Gizmos2D>() {
            g2.collect_into(&config, &mut frame.batch_2d);
        }
        if let Some(g3) = world.get_resource::<Gizmos3D>() {
            g3.collect_into(&config, &mut frame.batch_3d);
        }

        #[cfg(feature = "dimension-2d")]
        collect_renderers_2d(world, &config, &mut frame.batch_2d);

        #[cfg(feature = "dimension-3d")]
        collect_renderers_3d(world, &config, &mut frame.batch_3d);
    }

    world.insert_resource(frame);
}

#[cfg(all(not(feature = "server"), feature = "dimension-2d"))]
fn collect_renderers_2d(world: &mut World, config: &GizmoConfigStore, out: &mut crate::stream::GizmoPrimitiveBatch) {
    world.query_each::<(&acacia_ecs::transform2d::GlobalTransform2D, &GizmoRenderer2D), Active, ()>(
        |(tf, renderer)| {
            if !renderer.enabled || renderer.asset.is_empty() {
                return;
            }
            out.extend_filtered(
                &renderer.asset.batch,
                &crate::stream::GizmoBatchTransform {
                    matrix: affine2_to_mat4(tf.affine()),
                    tint: Some(renderer.tint),
                    line_width_scale: config.global_line_width_scale,
                    group: config.group(renderer.group),
                    layer_override: Some(renderer.layer_mask),
                    is_2d_override: Some(true),
                },
            );
        },
    );
}

#[cfg(all(not(feature = "server"), feature = "dimension-3d"))]
fn collect_renderers_3d(world: &mut World, config: &GizmoConfigStore, out: &mut crate::stream::GizmoPrimitiveBatch) {
    world.query_each::<(&acacia_ecs::transform3d::GlobalTransform3D, &GizmoRenderer3D), Active, ()>(
        |(tf, renderer)| {
            if !renderer.enabled || renderer.asset.is_empty() {
                return;
            }
            let matrix = glam::Mat4::from_scale_rotation_translation(tf.scale, tf.rotation, tf.position);
            out.extend_filtered(
                &renderer.asset.batch,
                &crate::stream::GizmoBatchTransform {
                    matrix,
                    tint: Some(renderer.tint),
                    line_width_scale: config.global_line_width_scale,
                    group: config.group(renderer.group),
                    layer_override: Some(renderer.layer_mask),
                    is_2d_override: Some(false),
                },
            );
        },
    );
}

#[cfg(not(feature = "server"))]
fn advance_gizmos_system(world: &mut World) {
    let delta_secs = world.get_resource::<Time>().as_deref().map_or(0.0, Time::delta_secs);
    if let Some(g2) = world.get_resource_mut::<Gizmos2D>() {
        g2.tick_and_clear_immediate(delta_secs);
    }
    if let Some(g3) = world.get_resource_mut::<Gizmos3D>() {
        g3.tick_and_clear_immediate(delta_secs);
    }
    if let Some(frame) = world.get_resource_mut::<GizmoRenderFrame>() {
        frame.clear();
    }
}
