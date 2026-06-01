use acacia_app::{App, Plugin};
use acacia_ecs::transform3d::GlobalTransform3D;
use acacia_ecs::Phase;
use acacia_loader::AssetServer;
use acacia_reflect::RemovalPolicy;

use crate::clip::AnimationClip3DLoader;
use crate::components::{
    Animator3D, PoseOutput, RagdollMapping, SkeletonRef, SkinRef, SocketAttachment,
};
use crate::graph::descriptor::AnimationGraphLoader;
use crate::graph::node::MirrorMappingLoader;
use crate::montage::MontageLoader;
use crate::morph::{MorphTargetLoader, MorphTargetRef, MorphWeights};
use crate::motion_matching::async_query::MotionMatchAsyncQueries;
use crate::motion_matching::database::MotionDatabaseLoader;
use crate::motion_matching::lod::MotionMatchLodConfig;
use crate::node_descriptors::register_animation_node_descriptors;
use crate::pose::BoneMaskLoader;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::SkeletonLoader;
use crate::skinning::{SkinLoader, SkinningData};
use crate::systems::{
    animation_evaluate, animation_transform_propagate, collect_socket_attachment_sources,
    root_motion_apply, sync_morph_targets_to_render, sync_skinned_mesh_renderers,
    update_socket_attachments, SocketAttachmentCache,
};
use crate::tags::AnimationTagEvent;

pub struct AnimationPlugin;

impl Plugin for AnimationPlugin {
    fn build(&self, app: &mut App) {
        // Register components with the ECS world.
        app.world.register_component::<SkeletonRef>("SkeletonRef");
        app.world.register_component::<SkinRef>("SkinRef");
        let animator_type = app.world.register_component::<Animator3D>("Animator3D");
        app.world.register_component::<PoseOutput>("PoseOutput");
        app.world.register_component::<SkinningData>("SkinningData");
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");
        app.world
            .register_component::<RootMotionDelta>("RootMotionDelta");
        let socket_type = app
            .world
            .register_component::<SocketAttachment>("SocketAttachment");
        if let Some(info) = app.world.component_registry_mut().get_mut(animator_type) {
            info.add_required::<RootMotionDelta>("RootMotionDelta", RemovalPolicy::Prevent);
        }
        if let Some(info) = app.world.component_registry_mut().get_mut(socket_type) {
            info.add_required::<GlobalTransform3D>("GlobalTransform3D", RemovalPolicy::Prevent);
        }
        app.world.component_registry_mut().rebuild_required_by();
        app.world.register_component::<MorphWeights>("MorphWeights");
        app.world
            .register_component::<MorphTargetRef>("MorphTargetRef");
        app.world
            .register_component::<RagdollMapping>("RagdollMapping");

        if let Some(registry) = app
            .world
            .get_resource_mut::<acacia_node::NodeComponentRegistry>()
        {
            register_animation_node_descriptors(registry);
        }

        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(AnimationClip3DLoader);
            server.register_loader(AnimationGraphLoader);
            server.register_loader(SkeletonLoader);
            server.register_loader(SkinLoader);
            server.register_loader(MontageLoader);
            server.register_loader(MirrorMappingLoader);
            server.register_loader(MotionDatabaseLoader);
            server.register_loader(BoneMaskLoader);
            server.register_loader(MorphTargetLoader);
        }

        // Events.
        app.add_event::<AnimationTagEvent>();
        if app.world.get_resource::<SocketAttachmentCache>().is_none() {
            app.add_resource(SocketAttachmentCache::default());
        }
        if app.world.get_resource::<MotionMatchLodConfig>().is_none() {
            app.add_resource(MotionMatchLodConfig::default());
        }
        if app
            .world
            .get_resource::<MotionMatchAsyncQueries>()
            .is_none()
        {
            app.add_resource(MotionMatchAsyncQueries::default());
        }

        // Scripts write animator parameters through LateUpdate; animation then
        // resolves final poses and render-visible transforms in PreRender.
        app.schedule
            .add_system_to_set(Phase::PreRender, "AnimEvaluate", animation_evaluate);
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
            "PhysicsDebugDraw",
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

    use super::AnimationPlugin;
    use crate::components::{Animator3D, SocketAttachment};
    use crate::graph::parameter::ParameterLayout;
    use crate::root_motion::RootMotionDelta;
    use crate::skeleton::BoneTransform;

    fn make_app() -> App {
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(AnimationPlugin);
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
