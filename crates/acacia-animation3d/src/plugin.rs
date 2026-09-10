use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

use crate::runtime_plugin::AnimationRuntimePlugin;
use crate::systems::{
    SkinnedMorphSyncCache, animation_transform_propagate, apply_transform_animation_targets,
    collect_animation_controller_outputs, collect_socket_attachment_sources,
    root_motion_clear_deactivated, sync_morph_targets_to_render, sync_skinned_mesh_renderers,
    update_socket_attachments,
};

pub struct AnimationPlugin3D;

impl Plugin for AnimationPlugin3D {
    fn build(&self, app: &mut App) {
        app.add_plugin(AnimationRuntimePlugin);
        if app.world.get_resource::<SkinnedMorphSyncCache>().is_none() {
            app.add_resource(SkinnedMorphSyncCache::default());
        }

        app.schedule.add_system_to_set(
            Phase::PreRender,
            "AnimEvaluate",
            root_motion_clear_deactivated,
        );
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
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "AnimationTransformPropagate",
            animation_transform_propagate,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "SocketAttachmentSources",
            collect_socket_attachment_sources,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "SocketAttachments",
            update_socket_attachments,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "SocketChildTransforms",
            animation_transform_propagate,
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
            app.schedule
                .configure_set_order(Phase::PreRender, before, after);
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
