use acacia_animation_core::{AnimationTagEvent, BoneMaskLoader};
use acacia_app::{App, Plugin};
use acacia_ecs::transform3d::WorldTransform3D;
use acacia_ecs::{ExecutionPlacement, Phase, ScheduleNodeKey};
use acacia_inspection::{InspectionProviderFactory, register_provider};
use acacia_loader::AssetServer;
use acacia_reflect::RemovalPolicy;

use crate::clip::AnimationClip3DLoader;
use crate::clip_source::{ClipStreamingBudget, ClipStreamingStats};
use crate::components::{
    Animator3D, PoseOutput, RagdollMapping3D, SkeletonRef, SkinRef, SocketAttachment3D, TransformAnimationTarget3D,
};
use crate::debug::AnimatorDebug3D;
use crate::graph::descriptor::AnimationGraph3DLoader;
use crate::graph::node::MirrorMappingLoader;
use crate::montage::Montage3DLoader;
use crate::morph::{MorphTargetLoader, MorphTargetRef, MorphWeights, ScriptedMorphWeights};
use crate::motion_matching::async_query::MotionMatchAsyncQueries;
use crate::motion_matching::database::MotionDatabaseLoader;
use crate::motion_matching::lod::MotionMatchLodConfig;
use crate::node_descriptors::register_animation_node_descriptors;
use crate::retarget::RetargetMapLoader;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::Skeleton3DLoader;
use crate::skinning::{Skin3DLoader, SkinningData};
use crate::socket::SocketAttachmentCache;
use crate::systems::{
    cadence::AnimationEvaluationCadence, clip_evictions::count_clip_segment_evictions,
    evaluation::AnimationControllerOutputCache, evaluation::AnimationGraphSkeletonMismatchReports,
    evaluation_cache::AnimationEvaluationCache, frame_demand::AnimationFrameDemandCache,
    frame_demand::request_animation_frames, root_motion::install_detachment_hooks, root_motion::root_motion_apply,
    root_motion::transform_propagation, simulation::animation_evaluate,
};

pub struct AnimationRuntimePlugin;

/// Marks a schedule whose world has the hooks of `install_detachment_hooks`,
/// since the plugin can be added more than once.
struct DetachmentHooks;

/// Teach `server` to load every asset kind the animation runtime reads.
pub fn register_animation_loaders(server: &mut AssetServer) {
    server.register_loader(AnimationClip3DLoader);
    server.register_loader(crate::clip::streaming::ClipSegmentLoader);
    server.register_loader(AnimationGraph3DLoader);
    server.register_loader(Skeleton3DLoader);
    server.register_loader(Skin3DLoader);
    server.register_loader(Montage3DLoader);
    server.register_loader(MirrorMappingLoader);
    server.register_loader(MotionDatabaseLoader);
    server.register_loader(BoneMaskLoader);
    server.register_loader(RetargetMapLoader);
    server.register_loader(MorphTargetLoader);
}

impl Plugin for AnimationRuntimePlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<SkeletonRef>("SkeletonRef");
        app.world.register_component::<SkinRef>("SkinRef");
        let animator_type = app.world.register_component::<Animator3D>("Animator3D");
        app.world.register_component::<PoseOutput>("PoseOutput");
        app.world
            .register_component::<TransformAnimationTarget3D>("TransformAnimationTarget3D");
        app.world.register_component::<SkinningData>("SkinningData");
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        app.world.register_component::<RootMotionDelta>("RootMotionDelta");
        let socket_type = app.world.register_component::<SocketAttachment3D>("SocketAttachment3D");
        assert!(app.world.component_registry_mut().add_required::<RootMotionDelta>(
            animator_type,
            "RootMotionDelta",
            RemovalPolicy::Prevent,
        ));
        assert!(app.world.component_registry_mut().add_required::<WorldTransform3D>(
            socket_type,
            "WorldTransform3D",
            RemovalPolicy::Prevent,
        ));
        app.world.component_registry_mut().rebuild_required_by();
        app.world.register_component::<MorphWeights>("MorphWeights");
        app.world
            .register_component::<ScriptedMorphWeights>("ScriptedMorphWeights");
        let morph_target_type = app.world.register_component::<MorphTargetRef>("MorphTargetRef");
        assert!(app.world.component_registry_mut().add_required::<ScriptedMorphWeights>(
            morph_target_type,
            "ScriptedMorphWeights",
            RemovalPolicy::Prevent,
        ));
        let ragdoll_type = app.world.register_component::<RagdollMapping3D>("RagdollMapping3D");
        app.world
            .register_component::<crate::ragdoll::RagdollControl>("RagdollControl");
        assert!(app.world.component_registry_mut().add_required::<crate::ragdoll::RagdollControl>(
            ragdoll_type,
            "RagdollControl",
            RemovalPolicy::Prevent,
        ));
        app.world.component_registry_mut().rebuild_required_by();
        app.world.register_component::<AnimatorDebug3D>("AnimatorDebug3D");

        if let Some(mut registry) = app.world.get_resource_mut::<acacia_node::NodeComponentRegistry>() {
            register_animation_node_descriptors(&mut registry);
        }

        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        register_animation_loaders(&mut app.world.resource_mut::<AssetServer>());

        app.add_event::<AnimationTagEvent>();
        acacia_animation_core::engine::checkpoints::register_domain(
            &mut app.world,
            crate::engine::checkpoints::CHECKPOINT_DOMAIN_3D,
            crate::systems::checkpoints::capture_3d,
        );
        if app.world.get_resource::<MotionMatchLodConfig>().is_none() {
            app.add_resource(MotionMatchLodConfig::default());
        }
        if app.world.get_resource::<MotionMatchAsyncQueries>().is_none() {
            app.add_resource(MotionMatchAsyncQueries::default());
        }
        add_default_resource::<SocketAttachmentCache>(app);
        if app.world.get_resource::<acacia_app::Time>().is_none() {
            app.add_resource(acacia_app::engine::TimeState::new().into_time());
        }
        add_default_resource::<acacia_app::FrameDemand>(app);
        add_default_resource::<AnimationControllerOutputCache>(app);
        add_default_resource::<AnimationEvaluationCache>(app);
        add_default_resource::<AnimationEvaluationCadence>(app);
        add_default_resource::<AnimationFrameDemandCache>(app);
        add_default_resource::<AnimationGraphSkeletonMismatchReports>(app);
        add_default_resource::<ClipStreamingBudget>(app);
        add_default_resource::<ClipStreamingStats>(app);

        #[cfg(feature = "runtime-render")]
        install_view_lod(app);
        if app.schedule.insert_marker::<DetachmentHooks>() {
            install_detachment_hooks(&mut app.world);
        }
        install_simulation::<false>(app, Phase::LateUpdate);
        install_simulation::<true>(app, Phase::FixedUpdate);
        #[cfg(feature = "physics")]
        install_physics_coupling(app);
        app.schedule.upsert_system(
            Phase::LateUpdate,
            animation_key(4),
            "AnimationFrameDemand",
            ExecutionPlacement::AnyWorker,
            request_animation_frames,
        );
        app.schedule
            .configure_set_order(Phase::LateUpdate, "AnimationTransformPropagate", "AnimationFrameDemand");
        app.schedule.upsert_system(
            Phase::EarlyUpdate,
            animation_key(9),
            "AnimationClipEvictions",
            ExecutionPlacement::AnyWorker,
            count_clip_segment_evictions,
        );
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "AnimationTransformPropagate", "PhysicsSync3D");
        register_provider(
            &mut app.world,
            InspectionProviderFactory(crate::inspection::animator_inspection_provider),
        );
    }
}

fn add_default_resource<R: acacia_core::Resource + Default>(app: &mut App) {
    if app.world.get_resource::<R>().is_none() {
        app.add_resource(R::default());
    }
}

pub(crate) fn animation_key(value: u64) -> ScheduleNodeKey {
    ScheduleNodeKey::new(0x4143_414e_494d_3344, value)
}

/// Early update runs once per frame, before the fixed ticks and the frame
/// clock's evaluation, so both clocks see one level per frame.
#[cfg(feature = "runtime-render")]
fn install_view_lod(app: &mut App) {
    add_default_resource::<crate::systems::AnimationViewLodVotes>(app);
    app.schedule.upsert_system(
        Phase::EarlyUpdate,
        animation_key(8),
        "AnimationViewLod",
        ExecutionPlacement::AnyWorker,
        crate::systems::select_animation_view_lod,
    );
}

#[cfg(feature = "physics")]
fn install_physics_coupling(app: &mut App) {
    add_default_resource::<crate::systems::physics_coupling::AnimationPhysicsCache>(app);
    app.schedule.upsert_exclusive_system(
        Phase::FixedUpdate,
        animation_key(7),
        "AnimationRagdollPrepare",
        crate::systems::animation_prepare_ragdolls,
    );
    app.schedule.upsert_system(
        Phase::FixedUpdate,
        animation_key(5),
        "AnimationPhysicsDrive",
        ExecutionPlacement::AnyWorker,
        crate::systems::physics_coupling::animation_drive_physics,
    );
    app.schedule.upsert_system(
        Phase::FixedUpdate,
        animation_key(6),
        "AnimationPhysicsBlend",
        ExecutionPlacement::AnyWorker,
        crate::systems::physics_coupling::animation_blend_physics,
    );
    for (before, after) in [
        ("AnimationRagdollPrepare", "AnimEvaluate"),
        ("AnimationRagdollPrepare", "PhysicsSync3D"),
        ("AnimationTransformPropagate", "AnimationPhysicsDrive"),
        ("PhysicsSync3D", "AnimationPhysicsDrive"),
        ("AnimationPhysicsDrive", "PhysicsStep3D"),
        ("PhysicsWriteback3D", "AnimationPhysicsBlend"),
        ("AnimationPhysicsDrive", "AnimationPhysicsBlend"),
        ("AnimationPhysicsBlend", "PhysicsPublishEvents3D"),
    ] {
        app.schedule.configure_set_order(Phase::FixedUpdate, before, after);
    }
}

fn install_simulation<const FIXED: bool>(app: &mut App, phase: Phase) {
    app.schedule.upsert_system(
        phase,
        animation_key(1),
        "AnimEvaluate",
        ExecutionPlacement::AnyWorker,
        animation_evaluate::<FIXED>,
    );
    app.schedule.upsert_system(
        phase,
        animation_key(2),
        "RootMotionApply",
        ExecutionPlacement::AnyWorker,
        root_motion_apply::<FIXED>,
    );
    app.schedule.upsert_boxed_system(
        phase,
        animation_key(3),
        "AnimationTransformPropagate",
        ExecutionPlacement::AnyWorker,
        transform_propagation(),
    );
    app.schedule
        .configure_set_order(phase, "AnimEvaluate", "RootMotionApply");
    app.schedule
        .configure_set_order(phase, "RootMotionApply", "AnimationTransformPropagate");
}
