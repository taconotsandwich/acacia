use acacia_app::{App, Plugin};
use acacia_ecs::engine::WorldPlacedComponents;
use acacia_ecs::{ExecutionPlacement, Phase};

use crate::components::SocketAttachment3D;
use crate::runtime_plugin::{AnimationRuntimePlugin, animation_key};
use crate::systems::{
    controller_outputs::apply_transform_animation_targets, controller_outputs::collect_animation_controller_outputs,
    evaluation::SkinnedMorphSyncCache, render_sync::sync_morph_targets_to_render,
    render_sync::sync_skinned_mesh_renderers, root_motion::root_motion_clear_deactivated,
    root_motion::transform_propagation, socket_attachments::collect_socket_attachment_sources,
    socket_attachments::update_socket_attachments,
};

pub struct AnimationPlugin3D;

impl Plugin for AnimationPlugin3D {
    fn build(&self, app: &mut App) {
        app.add_plugin(AnimationRuntimePlugin);
        WorldPlacedComponents::register::<SocketAttachment3D>(&mut app.world);
        if app.world.get_resource::<SkinnedMorphSyncCache>().is_none() {
            app.add_resource(SkinnedMorphSyncCache::default());
        }

        app.schedule
            .add_system_to_set(Phase::PreRender, "AnimEvaluate", root_motion_clear_deactivated);
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "AnimationControllerOutputs",
            collect_animation_controller_outputs,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "AnimationTransformTargets",
            apply_transform_animation_targets,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "AnimationSkinningToRender",
            sync_skinned_mesh_renderers,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "AnimationMorphTargetsToRender",
            sync_morph_targets_to_render,
        );
        app.schedule.upsert_boxed_system(
            Phase::PreRender,
            animation_key(12),
            "AnimationTransformPropagate",
            ExecutionPlacement::AnyWorker,
            transform_propagation(),
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "SocketAttachmentSources",
            collect_socket_attachment_sources,
        );
        app.schedule
            .add_system_to_set(Phase::PreRender, "SocketAttachments", update_socket_attachments);
        app.schedule.upsert_boxed_system(
            Phase::PreRender,
            animation_key(13),
            "SocketChildTransforms",
            ExecutionPlacement::AnyWorker,
            transform_propagation(),
        );

        for (before, after) in [
            ("AnimationControllerOutputs", "AnimationTransformTargets"),
            ("AnimationTransformTargets", "AnimationSkinningToRender"),
            ("AnimationTransformTargets", "AnimationTransformPropagate"),
            ("AnimationSkinningToRender", "AnimationMorphTargetsToRender"),
            ("AnimationMorphTargetsToRender", "CollectDrawLists"),
            ("AnimationMorphTargetsToRender", "FrustumCull"),
            ("AnimationMorphTargetsToRender", "PrepareCameraUniforms"),
            ("AnimationSkinningToRender", "FrustumCull"),
            ("AnimationSkinningToRender", "PrepareCameraUniforms"),
            ("AnimationTransformPropagate", "SocketAttachmentSources"),
            ("SocketAttachmentSources", "SocketAttachments"),
            ("SocketAttachments", "SocketChildTransforms"),
        ] {
            app.schedule.configure_set_order(Phase::PreRender, before, after);
        }
        for consumer in [
            "FrustumCull",
            "PrepareCameraUniforms",
            "LodSelect",
            "PrepareLights",
            "CollectDrawLists",
            "PrepareShadows",
            "PhysicsDebugDraw3D",
            "LineRendererRebuildMeshes",
            "TrailRendererUpdate",
            "LineRendererCollectDraws",
        ] {
            app.schedule
                .configure_set_order(Phase::PreRender, "SocketChildTransforms", consumer);
        }
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
