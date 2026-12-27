//! `AnimationPlugin2D` — the 2D animation domain's registration surface.
//!
//! Registers `SpriteAnimator`, `Animator2D`, `SkeletonRenderer`,
//! `SkeletonShadowCaster`, `SocketAttachment2D`, `TransformAnimationTarget2D`,
//! `SkeletonCollider`, and `RagdollMapping2D`, their `.node` descriptors, all
//! `.acaciadata` 2D animation and `BoneMask` loaders, sprite ticks, skeletal
//! evaluation, transform targets, socket propagation, `WorldPlacedComponents`,
//! checkpoints, optional `physics-2d` collider/ragdoll coupling, and the
//! effective-sprite override. Data-only: no GPU dependency.

use acacia_animation_core::{AnimationTagEvent, BoneMaskLoader};
use acacia_app::{App, Plugin};
use acacia_core::{Entity, RemovalPolicy, TypedComponentTypeId};
use acacia_ecs::engine::WorldPlacedComponents;
use acacia_ecs::world::World;
use acacia_ecs::{Active, ExecutionPlacement, Phase, ScheduleNodeKey, WorldTransform2D};
use acacia_inspection::{InspectionProviderFactory, register_provider};
use acacia_loader::{AssetServer, Handle};
use acacia_node::NodeComponentRegistry;
use acacia_render2d::effective_sprite::{EffectiveSpriteContributor, EffectiveSpriteRegistry, ResolveEffectiveSprite};
use acacia_render2d::sprite_asset::Sprite;

use crate::animator::{SpriteAnimator, SpriteAnimatorFinishedEvent, sprite_animator_tick_system};
use crate::graph::AnimationGraph2DLoader;
use crate::loader::SpriteAnimationClipLoader;
use crate::montage::Montage2DLoader;
use crate::node_descriptors::register_animation_2d_node_descriptors;
use crate::physics_sync::{RagdollMapping2D, SkeletonCollider};
use crate::renderer::{
    PREPARE_SKELETON_FRAME_2D_SET, PREPARE_SKELETON_RENDER_RESOURCES_2D_SET, SYNC_SKELETON_SHADOW_CASTER_2D_SET,
    SkeletonRenderer, SkeletonShadowCaster,
};
use crate::skeletal_animator::{
    ANIM_EVALUATE_2D_SET, Animator2D, CHECKPOINT_DOMAIN_2D, animator_2d_evaluate_system, capture_2d,
};
use crate::skeleton::{CustomSkinTable2D, Skeleton2DLoader, Skin2DLoader};
use crate::sockets::{
    SOCKET_ATTACHMENT_SOURCES_2D_SET, SOCKET_ATTACHMENTS_2D_SET, SOCKET_CHILD_TRANSFORMS_2D_SET, SocketAttachment2D,
    SocketAttachmentCache2D, collect_socket_attachment_2d_sources, install_socket_detachment_hook_2d,
    propagate_socket_children_2d, update_socket_attachments_2d,
};
use crate::tracks::AnimationClip2DLoader;
use crate::transform_target::{
    TRANSFORM_ANIMATION_TARGET_SOURCES_2D_SET, TRANSFORM_ANIMATION_TARGETS_2D_SET, TransformAnimationTarget2D,
    TransformAnimationTargetCache2D, apply_transform_animation_targets_2d,
    collect_transform_animation_target_2d_sources,
};

/// Id this crate registers its effective-sprite override under. Stable so a
/// double-installed plugin replaces rather than duplicates.
pub const SPRITE_ANIMATOR_OVERRIDE_ID: &str = "acacia-animation2d::SpriteAnimator";

/// Schedule set name for propagating 2D transforms written by [`TransformAnimationTarget2D`]
/// before 2D socket sources snapshot [`WorldTransform2D`].
pub const ANIM_TRANSFORM_PROPAGATE_2D_SET: &str = "AnimationTransformPropagate2D";

/// Marker preventing duplicate required-component / detachment-hook setup when
/// `AnimationPlugin2D` is installed more than once.
struct SocketPluginHooks2D;

fn skel_key(id: u64) -> ScheduleNodeKey {
    ScheduleNodeKey::new(u64::from_be_bytes(*b"ACSKEL2D"), id)
}

/// Sprite the entity's `SpriteAnimator` resolves for the current playhead, or
/// `None` when the entity has no active animator, the clip has not loaded,
/// or the clip has no frames — in which case the authored sprite is drawn.
pub fn sprite_animator_effective_sprite(world: &World, entity: Entity) -> Option<Handle<Sprite>> {
    world
        .query_one::<&SpriteAnimator, Active, ()>(entity)?
        .get()
        .current_sprite()
}

/// Register the `SpriteAnimator` override into `world`'s
/// [`EffectiveSpriteRegistry`], creating the resource when absent so plugin
/// install order does not matter.
pub fn register_sprite_animator_effective_sprite(app: &mut App) {
    if app.world.get_resource::<EffectiveSpriteRegistry>().is_none() {
        app.add_resource(EffectiveSpriteRegistry::new());
    }
    let resolve: ResolveEffectiveSprite = sprite_animator_effective_sprite;
    app.world
        .resource_mut::<EffectiveSpriteRegistry>()
        .register(EffectiveSpriteContributor::new(
            SPRITE_ANIMATOR_OVERRIDE_ID,
            TypedComponentTypeId::<SpriteAnimator>::of().value(),
            resolve,
        ));
}

/// Register every `.acaciadata` asset loader owned by the 2D animation package.
pub fn register_animation_2d_loaders(server: &mut AssetServer) {
    server.register_loader(SpriteAnimationClipLoader);
    server.register_loader(Skeleton2DLoader);
    server.register_loader(Skin2DLoader);
    server.register_loader(AnimationClip2DLoader);
    server.register_loader(AnimationGraph2DLoader);
    server.register_loader(Montage2DLoader);
    server.register_loader(BoneMaskLoader);
}

/// The animator and the tick that moves it, which is all a world playing clips it
/// already holds needs.
pub(crate) fn add_animator_tick(app: &mut App) {
    app.world.register_component::<SpriteAnimator>("SpriteAnimator");
    app.world.register_event::<SpriteAnimatorFinishedEvent>();
    app.schedule
        .add_system_to_set(Phase::Update, "SpriteAnimatorTick", sprite_animator_tick_system);
}

fn install_skeletal_animator(app: &mut App) {
    app.world.register_component::<Animator2D>("Animator2D");
    app.world.register_component::<SkeletonRenderer>("SkeletonRenderer");
    app.world
        .register_component::<SkeletonShadowCaster>("SkeletonShadowCaster");
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    let socket_type = app.world.register_component::<SocketAttachment2D>("SocketAttachment2D");
    app.world
        .register_component::<TransformAnimationTarget2D>("TransformAnimationTarget2D");
    app.world.register_component::<SkeletonCollider>("SkeletonCollider");
    app.world.register_component::<RagdollMapping2D>("RagdollMapping2D");

    WorldPlacedComponents::register::<SocketAttachment2D>(&mut app.world);
    if app.schedule.insert_marker::<SocketPluginHooks2D>() {
        assert!(app.world.component_registry_mut().add_required::<WorldTransform2D>(
            socket_type,
            "WorldTransform2D",
            RemovalPolicy::Prevent,
        ));
        app.world.component_registry_mut().rebuild_required_by();
        install_socket_detachment_hook_2d(&mut app.world);
    }

    if app.world.get_resource::<CustomSkinTable2D>().is_none() {
        app.add_resource(CustomSkinTable2D::new());
    }
    if app.world.get_resource::<SocketAttachmentCache2D>().is_none() {
        app.add_resource(SocketAttachmentCache2D::default());
    }
    if app.world.get_resource::<TransformAnimationTargetCache2D>().is_none() {
        app.add_resource(TransformAnimationTargetCache2D::default());
    }
    app.add_event::<AnimationTagEvent>();
    acacia_animation_core::engine::checkpoints::register_domain(&mut app.world, CHECKPOINT_DOMAIN_2D, capture_2d);

    app.schedule.upsert_system(
        Phase::LateUpdate,
        skel_key(1),
        ANIM_EVALUATE_2D_SET,
        ExecutionPlacement::AnyWorker,
        animator_2d_evaluate_system::<false>,
    );
    app.schedule.upsert_system(
        Phase::FixedUpdate,
        skel_key(2),
        ANIM_EVALUATE_2D_SET,
        ExecutionPlacement::AnyWorker,
        animator_2d_evaluate_system::<true>,
    );

    install_targets_and_sockets(app, Phase::LateUpdate, 3);
    app.schedule.configure_set_order(
        Phase::LateUpdate,
        ANIM_EVALUATE_2D_SET,
        TRANSFORM_ANIMATION_TARGET_SOURCES_2D_SET,
    );
    app.schedule.configure_set_order(
        Phase::LateUpdate,
        SOCKET_CHILD_TRANSFORMS_2D_SET,
        "AnimationCheckpointCapture",
    );

    install_targets_and_sockets(app, Phase::FixedUpdate, 9);
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        ANIM_EVALUATE_2D_SET,
        TRANSFORM_ANIMATION_TARGET_SOURCES_2D_SET,
    );
    app.schedule
        .configure_set_order(Phase::FixedUpdate, SOCKET_CHILD_TRANSFORMS_2D_SET, "PhysicsSync2D");

    install_targets_and_sockets(app, Phase::PreRender, 15);
    app.schedule.configure_set_order(
        Phase::PreRender,
        "PropagateTransforms",
        TRANSFORM_ANIMATION_TARGET_SOURCES_2D_SET,
    );
    for consumer in [
        SYNC_SKELETON_SHADOW_CASTER_2D_SET,
        PREPARE_SKELETON_RENDER_RESOURCES_2D_SET,
        PREPARE_SKELETON_FRAME_2D_SET,
        "PrepareShadow2DFrame",
        "PrepareLight2DViewport",
        "PrepareZones",
        "PrepareWorldText",
        "UIPaint",
        "CollectGizmos",
    ] {
        app.schedule
            .configure_set_order(Phase::PreRender, SOCKET_CHILD_TRANSFORMS_2D_SET, consumer);
    }

    #[cfg(feature = "physics-2d")]
    install_physics_2d(app);
}

fn install_targets_and_sockets(app: &mut App, phase: Phase, key_base: u64) {
    app.schedule.upsert_system(
        phase,
        skel_key(key_base),
        TRANSFORM_ANIMATION_TARGET_SOURCES_2D_SET,
        ExecutionPlacement::AnyWorker,
        collect_transform_animation_target_2d_sources,
    );
    app.schedule.upsert_system(
        phase,
        skel_key(key_base + 1),
        TRANSFORM_ANIMATION_TARGETS_2D_SET,
        ExecutionPlacement::AnyWorker,
        apply_transform_animation_targets_2d,
    );
    app.schedule.upsert_exclusive_system(
        phase,
        skel_key(key_base + 2),
        ANIM_TRANSFORM_PROPAGATE_2D_SET,
        World::propagate_transforms_2d,
    );
    app.schedule.upsert_system(
        phase,
        skel_key(key_base + 3),
        SOCKET_ATTACHMENT_SOURCES_2D_SET,
        ExecutionPlacement::AnyWorker,
        collect_socket_attachment_2d_sources,
    );
    app.schedule.upsert_system(
        phase,
        skel_key(key_base + 4),
        SOCKET_ATTACHMENTS_2D_SET,
        ExecutionPlacement::AnyWorker,
        update_socket_attachments_2d,
    );
    app.schedule.upsert_system(
        phase,
        skel_key(key_base + 5),
        SOCKET_CHILD_TRANSFORMS_2D_SET,
        ExecutionPlacement::AnyWorker,
        propagate_socket_children_2d,
    );
    for (before, after) in [
        (
            TRANSFORM_ANIMATION_TARGET_SOURCES_2D_SET,
            TRANSFORM_ANIMATION_TARGETS_2D_SET,
        ),
        (TRANSFORM_ANIMATION_TARGETS_2D_SET, ANIM_TRANSFORM_PROPAGATE_2D_SET),
        (ANIM_TRANSFORM_PROPAGATE_2D_SET, SOCKET_ATTACHMENT_SOURCES_2D_SET),
        (SOCKET_ATTACHMENT_SOURCES_2D_SET, SOCKET_ATTACHMENTS_2D_SET),
        (SOCKET_ATTACHMENTS_2D_SET, SOCKET_CHILD_TRANSFORMS_2D_SET),
    ] {
        app.schedule.configure_set_order(phase, before, after);
    }
}

#[cfg(feature = "physics-2d")]
fn install_physics_2d(app: &mut App) {
    use crate::physics_sync::{
        ANIM_PHYSICS_BLEND_2D_SET, ANIM_PHYSICS_DRIVE_2D_SET, ANIM_RAGDOLL_PREPARE_2D_SET, AnimationPhysicsCache2D,
        SKELETON_COLLIDER_SYNC_2D_SET, SkeletonColliderSyncCache, animation_blend_physics_2d,
        animation_drive_physics_2d, animation_prepare_ragdolls_2d, skeleton_collider_sync_system,
    };

    app.world
        .register_component::<acacia_physics2d::Collider2D>("Collider2D");
    app.world
        .register_component::<acacia_physics2d::Rigidbody2D>("Rigidbody2D");
    if app.world.get_resource::<SkeletonColliderSyncCache>().is_none() {
        app.add_resource(SkeletonColliderSyncCache::default());
    }
    if app.world.get_resource::<AnimationPhysicsCache2D>().is_none() {
        app.add_resource(AnimationPhysicsCache2D::default());
    }

    app.schedule.upsert_exclusive_system(
        Phase::LateUpdate,
        skel_key(21),
        SKELETON_COLLIDER_SYNC_2D_SET,
        skeleton_collider_sync_system,
    );
    app.schedule
        .configure_set_order(Phase::LateUpdate, ANIM_EVALUATE_2D_SET, SKELETON_COLLIDER_SYNC_2D_SET);

    app.schedule.upsert_exclusive_system(
        Phase::FixedUpdate,
        skel_key(22),
        SKELETON_COLLIDER_SYNC_2D_SET,
        skeleton_collider_sync_system,
    );
    app.schedule.upsert_exclusive_system(
        Phase::FixedUpdate,
        skel_key(23),
        ANIM_RAGDOLL_PREPARE_2D_SET,
        animation_prepare_ragdolls_2d,
    );
    app.schedule.upsert_system(
        Phase::FixedUpdate,
        skel_key(24),
        ANIM_PHYSICS_DRIVE_2D_SET,
        ExecutionPlacement::AnyWorker,
        animation_drive_physics_2d,
    );
    app.schedule.upsert_system(
        Phase::FixedUpdate,
        skel_key(25),
        ANIM_PHYSICS_BLEND_2D_SET,
        ExecutionPlacement::AnyWorker,
        animation_blend_physics_2d,
    );

    for (before, after) in [
        (ANIM_RAGDOLL_PREPARE_2D_SET, ANIM_EVALUATE_2D_SET),
        (ANIM_RAGDOLL_PREPARE_2D_SET, "PhysicsSync2D"),
        (ANIM_EVALUATE_2D_SET, SKELETON_COLLIDER_SYNC_2D_SET),
        (SKELETON_COLLIDER_SYNC_2D_SET, "PhysicsSync2D"),
        (SOCKET_CHILD_TRANSFORMS_2D_SET, ANIM_PHYSICS_DRIVE_2D_SET),
        ("PhysicsSync2D", ANIM_PHYSICS_DRIVE_2D_SET),
        (ANIM_PHYSICS_DRIVE_2D_SET, "PhysicsStep2D"),
        ("PhysicsWriteback2D", ANIM_PHYSICS_BLEND_2D_SET),
        (ANIM_PHYSICS_DRIVE_2D_SET, ANIM_PHYSICS_BLEND_2D_SET),
        (ANIM_PHYSICS_BLEND_2D_SET, "PhysicsPublishEvents2D"),
    ] {
        app.schedule.configure_set_order(Phase::FixedUpdate, before, after);
    }
}

pub struct AnimationPlugin2D;

impl Plugin for AnimationPlugin2D {
    fn build(&self, app: &mut App) {
        add_animator_tick(app);
        install_skeletal_animator(app);

        if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_animation_2d_node_descriptors(&mut registry);
        }

        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        register_animation_2d_loaders(&mut app.world.resource_mut::<AssetServer>());

        register_sprite_animator_effective_sprite(app);
        register_provider(
            &mut app.world,
            InspectionProviderFactory(crate::inspection::sprite_inspection_provider),
        );
        register_provider(
            &mut app.world,
            InspectionProviderFactory(crate::inspection::animator_2d_inspection_provider),
        );
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
