use acacia_app::{App, Plugin};
use acacia_ecs::transform3d::GlobalTransform3D;
use acacia_loader::AssetServer;
use acacia_reflect::RemovalPolicy;

use crate::clip::AnimationClipLoader3D;
use crate::components::{
    Animator3D, PoseOutput, RagdollMapping, SkeletonRef, SkinRef, SocketAttachment,
    TransformAnimationTarget3D,
};
use crate::graph::descriptor::AnimationGraphLoader;
use crate::graph::node::MirrorMappingLoader;
use crate::montage::MontageLoader;
use crate::morph::{MorphTargetLoader, MorphTargetRef, MorphWeights, ScriptedMorphWeights};
use crate::motion_matching::async_query::MotionMatchAsyncQueries;
use crate::motion_matching::database::MotionDatabaseLoader;
use crate::motion_matching::lod::MotionMatchLodConfig;
use crate::node_descriptors::register_animation_node_descriptors;
use crate::pose::BoneMaskLoader;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::SkeletonLoader;
use crate::skinning::{SkinLoader, SkinningData};
use crate::tags::AnimationTagEvent;

pub struct AnimationRuntimePlugin;

impl Plugin for AnimationRuntimePlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<SkeletonRef>("SkeletonRef");
        app.world.register_component::<SkinRef>("SkinRef");
        let animator_type = app.world.register_component::<Animator3D>("Animator3D");
        app.world.register_component::<PoseOutput>("PoseOutput");
        app.world
            .register_component::<TransformAnimationTarget3D>("TransformAnimationTarget3D");
        app.world.register_component::<SkinningData>("SkinningData");
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");
        app.world
            .register_component::<RootMotionDelta>("RootMotionDelta");
        let socket_type = app
            .world
            .register_component::<SocketAttachment>("SocketAttachment");
        assert!(
            app.world
                .component_registry_mut()
                .add_required::<RootMotionDelta>(
                    animator_type,
                    "RootMotionDelta",
                    RemovalPolicy::Prevent,
                )
        );
        assert!(
            app.world
                .component_registry_mut()
                .add_required::<GlobalTransform3D>(
                    socket_type,
                    "GlobalTransform3D",
                    RemovalPolicy::Prevent,
                )
        );
        app.world.component_registry_mut().rebuild_required_by();
        app.world.register_component::<MorphWeights>("MorphWeights");
        app.world
            .register_component::<ScriptedMorphWeights>("ScriptedMorphWeights");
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
            server.register_loader(AnimationClipLoader3D);
            server.register_loader(AnimationGraphLoader);
            server.register_loader(SkeletonLoader);
            server.register_loader(SkinLoader);
            server.register_loader(MontageLoader);
            server.register_loader(MirrorMappingLoader);
            server.register_loader(MotionDatabaseLoader);
            server.register_loader(BoneMaskLoader);
            server.register_loader(MorphTargetLoader);
        }

        app.add_event::<AnimationTagEvent>();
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
    }
}
