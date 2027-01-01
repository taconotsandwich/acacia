#[cfg(not(feature = "server"))]
use acacia_app::Time;
use acacia_app::{App, Plugin};
#[cfg(all(not(feature = "server"), any(feature = "dimension-2d", feature = "dimension-3d")))]
use acacia_core::engine::ToGlam;
#[cfg(all(not(feature = "server"), any(feature = "dimension-2d", feature = "dimension-3d")))]
use acacia_ecs::Active;
#[cfg(not(feature = "server"))]
use acacia_ecs::{Phase, World};

#[cfg(not(feature = "server"))]
use crate::config::{GizmoConfig, GizmoConfigStore};
#[cfg(not(feature = "server"))]
use crate::gizmos2d::Gizmos2D;
#[cfg(not(feature = "server"))]
use crate::gizmos3d::Gizmos3D;
#[cfg(all(not(feature = "server"), feature = "dimension-2d"))]
use crate::retained::GizmoRenderer2D;
#[cfg(all(not(feature = "server"), feature = "dimension-3d"))]
use crate::retained::GizmoRenderer3D;
#[cfg(all(not(feature = "server"), feature = "dimension-2d"))]
use crate::retained::affine2_to_mat4;
#[cfg(not(feature = "server"))]
use crate::stream::GizmoRenderFrame;

/// Schedule set label for the `Phase::PreRender` gizmo collection system.
pub const COLLECT_GIZMOS_SET: &str = "CollectGizmos";
/// Schedule set label for the `Phase::PostRender` gizmo advance/clear system.
pub const ADVANCE_GIZMOS_SET: &str = "AdvanceGizmos";

/// Marks the plugin installed, and whether this build draws gizmos.
#[cfg(not(feature = "server"))]
struct GizmosPluginInstalled {
    /// False in a release player: collection then leaves the frame empty.
    draws: bool,
}

#[cfg(not(feature = "server"))]
impl acacia_ecs::Resource for GizmosPluginInstalled {}

/// Installs [`GizmoConfig`], [`Gizmos2D`], [`Gizmos3D`], and [`GizmoRenderFrame`],
/// collecting primitives in `Phase::PreRender` and ticking timed draws in `Phase::PostRender`.
///
/// Installation is idempotent. Under the `server` feature it only registers the
/// renderer components, so that a scene holding one loads.
/// A release player installs the same resources and systems, and they draw nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct GizmosPlugin;

impl Plugin for GizmosPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(feature = "server")]
        crate::descriptor::register_gizmo_renderers(&mut app.world);

        #[cfg(not(feature = "server"))]
        install(app, crate::recorder::BUILD_DRAWS_GIZMOS);
    }
}

/// Installs the gizmo resources and systems once. With `draws` false, the
/// release configuration, every gizmo call records nothing and collection
/// leaves the frame empty.
#[cfg(not(feature = "server"))]
pub(crate) fn install(app: &mut App, draws: bool) {
    if app.world.get_resource::<GizmosPluginInstalled>().is_some() {
        return;
    }
    app.add_resource(GizmosPluginInstalled { draws });
    if app.world.get_resource::<GizmoConfig>().is_none() {
        app.add_resource(GizmoConfig::default());
    }
    if app.world.get_resource::<Gizmos2D>().is_none() {
        let mut gizmos = Gizmos2D::default();
        gizmos.recorder.draws = draws;
        app.add_resource(gizmos);
    }
    if app.world.get_resource::<Gizmos3D>().is_none() {
        let mut gizmos = Gizmos3D::default();
        gizmos.recorder.draws = draws;
        app.add_resource(gizmos);
    }
    if app.world.get_resource::<GizmoRenderFrame>().is_none() {
        app.add_resource(GizmoRenderFrame::default());
    }
    crate::descriptor::register_gizmo_renderers(&mut app.world);
    app.add_exclusive_system_to_set(Phase::PreRender, COLLECT_GIZMOS_SET, collect_gizmos_system);
    app.add_exclusive_system_to_set(Phase::PostRender, ADVANCE_GIZMOS_SET, advance_gizmos_system);
    app.schedule
        .configure_set_order(Phase::PreRender, "PropagateTransforms", COLLECT_GIZMOS_SET);
}

#[cfg(not(feature = "server"))]
fn collect_gizmos_system(world: &mut World) {
    let draws = world
        .get_resource::<GizmosPluginInstalled>()
        .is_some_and(|installed| installed.draws);
    let config = world
        .get_resource::<GizmoConfig>()
        .as_deref()
        .map(GizmoConfigStore::of)
        .cloned()
        .unwrap_or_default();
    let mut frame = world.remove_resource::<GizmoRenderFrame>().unwrap_or_default();
    frame.clear();

    if draws && config.is_enabled() {
        if let Some(g2) = world.get_resource::<Gizmos2D>() {
            crate::engine::collect_gizmos_2d(&g2, &config, &mut frame.batch_2d);
        }
        if let Some(g3) = world.get_resource::<Gizmos3D>() {
            crate::engine::collect_gizmos_3d(&g3, &config, &mut frame.batch_3d);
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
    world.query_each::<(&acacia_ecs::transform2d::WorldTransform2D, &GizmoRenderer2D), Active, ()>(|(tf, renderer)| {
        if renderer.gizmo.is_empty() {
            return;
        }
        out.extend_filtered(
            &renderer.gizmo.batch,
            &crate::stream::GizmoBatchTransform {
                matrix: affine2_to_mat4(tf.to_matrix().to_glam()),
                tint: Some(renderer.tint),
                line_width_scale: config.global_line_width_scale,
                group: config.group(renderer.group()),
                layer_override: Some(renderer.layer_mask),
                is_2d_override: Some(true),
            },
        );
    });
}

#[cfg(all(not(feature = "server"), feature = "dimension-3d"))]
fn collect_renderers_3d(world: &mut World, config: &GizmoConfigStore, out: &mut crate::stream::GizmoPrimitiveBatch) {
    world.query_each::<(&acacia_ecs::transform3d::WorldTransform3D, &GizmoRenderer3D), Active, ()>(|(tf, renderer)| {
        if renderer.gizmo.is_empty() {
            return;
        }
        let matrix = glam::Mat4::from_scale_rotation_translation(
            tf.scale().to_glam(),
            tf.rotation().to_glam(),
            tf.position().to_glam(),
        );
        out.extend_filtered(
            &renderer.gizmo.batch,
            &crate::stream::GizmoBatchTransform {
                matrix,
                tint: Some(renderer.tint),
                line_width_scale: config.global_line_width_scale,
                group: config.group(renderer.group()),
                layer_override: Some(renderer.layer_mask),
                is_2d_override: Some(false),
            },
        );
    });
}

#[cfg(not(feature = "server"))]
fn advance_gizmos_system(world: &mut World) {
    let delta_secs = world.get_resource::<Time>().as_deref().map_or(0.0, Time::delta_secs);
    if let Some(mut g2) = world.get_resource_mut::<Gizmos2D>() {
        crate::engine::tick_and_clear_gizmos_2d(&mut g2, delta_secs);
    }
    if let Some(mut g3) = world.get_resource_mut::<Gizmos3D>() {
        crate::engine::tick_and_clear_gizmos_3d(&mut g3, delta_secs);
    }
    if let Some(mut frame) = world.get_resource_mut::<GizmoRenderFrame>() {
        frame.clear();
    }
}
