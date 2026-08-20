use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

use crate::runtime_plugin::AnimationRuntimePlugin;
use crate::socket::SocketAttachmentCache;
use crate::systems::{
    animation_evaluate, animation_transform_propagate, apply_transform_animation_targets,
    collect_animation_controller_outputs, collect_socket_attachment_sources, root_motion_apply,
    sync_morph_targets_to_render, sync_skinned_mesh_renderers, update_socket_attachments,
    AnimationControllerOutputCache, AnimationGraphSkeletonMismatchReports,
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

        // Scripts write animator parameters through LateUpdate; animation then
        // resolves final poses and render-visible transforms in PreRender.
        app.schedule
            .add_system_to_set(Phase::PreRender, "AnimEvaluate", animation_evaluate);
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
mod tests {
    use acacia_app::App;
    use acacia_core::AssetId;
    use acacia_ecs::transform3d::GlobalTransform3D;
    use acacia_node::NodePlugin;
    use glam::{Quat, Vec3};

    use super::AnimationPlugin3D;
    use crate::components::{Animator3D, SocketAttachment};
    use crate::graph::parameter::ParameterLayout;
    use crate::root_motion::RootMotionDelta;
    use crate::skeleton::BoneTransform;

    fn make_app() -> App {
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(AnimationPlugin3D);
        app
    }

    #[test]
    fn plugin_builds_without_panic() {
        let _app = make_app();
    }

    #[test]
    fn animator_requires_root_motion_delta() {
        let mut app = make_app();
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
        );

        assert!(app.world.get_component::<RootMotionDelta>(entity).is_some());
    }

    #[test]
    fn socket_attachment_requires_global_transform() {
        let mut app = make_app();
        let skeleton_entity = app.world.spawn();
        let socket_entity = app.world.spawn();
        app.world.add_component(
            socket_entity,
            SocketAttachment {
                skeleton_entity,
                bone_index: 0,
                local_offset: BoneTransform {
                    translation: Vec3::ZERO,
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            },
        );

        assert!(app
            .world
            .get_component::<GlobalTransform3D>(socket_entity)
            .is_some());
    }
}
