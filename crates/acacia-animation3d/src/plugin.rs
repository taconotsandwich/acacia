use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

use crate::runtime_plugin::AnimationRuntimePlugin;
use crate::socket::SocketAttachmentCache;
use crate::systems::{
    animation_evaluate, animation_transform_propagate, apply_transform_animation_targets,
    collect_animation_controller_outputs, collect_socket_attachment_sources,
    request_animation_frames, root_motion_apply, root_motion_clear_deactivated,
    sync_morph_targets_to_render, sync_skinned_mesh_renderers, update_socket_attachments,
    AnimationControllerOutputCache, AnimationEvaluationCache, AnimationFrameDemandCache,
    AnimationGraphSkeletonMismatchReports, SkinnedMorphSyncCache,
};

pub struct AnimationPlugin3D;

impl Plugin for AnimationPlugin3D {
    fn build(&self, app: &mut App) {
        app.add_plugin(AnimationRuntimePlugin);
        if app.world.get_resource::<SocketAttachmentCache>().is_none() {
            app.add_resource(SocketAttachmentCache::default());
        }
        if app
            .world
            .get_resource::<AnimationControllerOutputCache>()
            .is_none()
        {
            app.add_resource(AnimationControllerOutputCache::default());
        }
        if app
            .world
            .get_resource::<AnimationGraphSkeletonMismatchReports>()
            .is_none()
        {
            app.add_resource(AnimationGraphSkeletonMismatchReports::default());
        }
        if app
            .world
            .get_resource::<AnimationEvaluationCache>()
            .is_none()
        {
            app.add_resource(AnimationEvaluationCache::default());
        }
        if app
            .world
            .get_resource::<AnimationFrameDemandCache>()
            .is_none()
        {
            app.add_resource(AnimationFrameDemandCache::default());
        }
        if app.world.get_resource::<SkinnedMorphSyncCache>().is_none() {
            app.add_resource(SkinnedMorphSyncCache::default());
        }

        // Observe animator state after gameplay systems and keep on-demand
        // rendering alive only while animation can still change the frame.
        app.schedule.add_system_to_set(
            Phase::LateUpdate,
            "AnimationFrameDemand",
            request_animation_frames,
        );

        // Animation resolves final poses and render-visible transforms only on
        // iterations where the host selected rendering work.
        app.schedule
            .add_system_to_set(Phase::PreRender, "AnimEvaluate", animation_evaluate);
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
        app.schedule
            .add_system_to_set(Phase::PreRender, "RootMotionApply", root_motion_apply);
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

        // System ordering.
        app.schedule
            .configure_set_order(Phase::PreRender, "AnimEvaluate", "RootMotionApply");
        app.schedule.configure_set_order(
            Phase::PreRender,
            "AnimEvaluate",
            "AnimationControllerOutputs",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "AnimationControllerOutputs",
            "AnimationTransformTargets",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "AnimationTransformTargets",
            "RootMotionApply",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "AnimationTransformTargets",
            "AnimationSkinningToRender",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "AnimationTransformTargets",
            "AnimationMorphTargetsToRender",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "AnimationSkinningToRender",
            "AnimationMorphTargetsToRender",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "AnimationMorphTargetsToRender",
            "CollectDrawLists",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "AnimEvaluate",
            "AnimationSkinningToRender",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "AnimationSkinningToRender",
            "FrustumCull",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "AnimationSkinningToRender",
            "PrepareCameraUniforms",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "RootMotionApply",
            "AnimationTransformPropagate",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "AnimationTransformPropagate",
            "SocketAttachmentSources",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SocketAttachmentSources",
            "SocketAttachments",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SocketAttachments",
            "SocketChildTransforms",
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "SocketChildTransforms", "FrustumCull");
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SocketChildTransforms",
            "PrepareCameraUniforms",
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "SocketChildTransforms", "LodSelect");
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SocketChildTransforms",
            "PrepareLights",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SocketChildTransforms",
            "CollectDrawLists",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SocketChildTransforms",
            "PrepareShadows",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SocketChildTransforms",
            "PhysicsDebugDraw3D",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SocketChildTransforms",
            "LineRendererRebuildMeshes",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SocketChildTransforms",
            "TrailRendererUpdate",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SocketChildTransforms",
            "LineRendererCollectDraws",
        );
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
