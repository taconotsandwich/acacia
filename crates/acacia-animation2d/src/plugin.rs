//! `AnimationPlugin2D` — the 2D animation domain's registration surface.
//!
//! Registers `SpriteAnimator` and skeletal `Animator2D`, their `.node`
//! descriptors, all `.acaciadata` 2D animation and `BoneMask` loaders, the
//! `Phase::Update` sprite tick, the `Phase::LateUpdate` (`Frame`) and
//! `Phase::FixedUpdate` (`Fixed`) skeletal evaluation sets,
//! `CHECKPOINT_DOMAIN_2D` capture/restore, and the effective-sprite override.
//! Data-only: no GPU dependency.

use acacia_animation_core::{AnimationTagEvent, BoneMaskLoader};
use acacia_app::{App, Plugin};
use acacia_core::{Entity, TypedComponentTypeId};
use acacia_ecs::world::World;
use acacia_ecs::{Active, ExecutionPlacement, Phase, ScheduleNodeKey};
use acacia_inspection::{InspectionProviderFactory, register_provider};
use acacia_loader::{AssetServer, Handle};
use acacia_node::NodeComponentRegistry;
use acacia_render2d::effective_sprite::{EffectiveSpriteContributor, EffectiveSpriteRegistry, ResolveEffectiveSprite};
use acacia_render2d::sprite_asset::Sprite;

use crate::animator::{SpriteAnimator, SpriteAnimatorFinishedEvent, sprite_animator_tick_system};
use crate::loader::SpriteAnimationClipLoader;
use crate::node_descriptors::{
    register_animator_2d_descriptor, register_skeleton_renderer_descriptor, register_skeleton_shadow_caster_descriptor,
    register_sprite_animator_descriptor,
};
use crate::renderer::{SkeletonRenderer, SkeletonShadowCaster};
use crate::skeletal_animator::{
    ANIM_EVALUATE_2D_SET, Animator2D, CHECKPOINT_DOMAIN_2D, animator_2d_evaluate_system, capture_2d,
};
use crate::skeleton::{CustomSkinTable2D, Skeleton2DLoader, Skin2DLoader};
use crate::tracks::AnimationClip2DLoader;

/// Id this crate registers its effective-sprite override under. Stable so a
/// double-installed plugin replaces rather than duplicates.
pub const SPRITE_ANIMATOR_OVERRIDE_ID: &str = "acacia-animation2d::SpriteAnimator";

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
    server.register_loader(BoneMaskLoader);
}

/// The animator and the tick that moves it, which is all a world playing clips it
/// already holds needs.
pub(crate) fn add_animator_tick(app: &mut App) {
    app.world.register_component::<SpriteAnimator>("SpriteAnimator");
    app.world.register_event::<SpriteAnimatorFinishedEvent>();
    // The tick only writes its own component — no cross-system hazards.
    app.schedule
        .add_system_to_set(Phase::Update, "SpriteAnimatorTick", sprite_animator_tick_system);
}

fn install_skeletal_animator(app: &mut App) {
    app.world.register_component::<Animator2D>("Animator2D");
    app.world.register_component::<SkeletonRenderer>("SkeletonRenderer");
    app.world
        .register_component::<SkeletonShadowCaster>("SkeletonShadowCaster");
    if app.world.get_resource::<CustomSkinTable2D>().is_none() {
        app.add_resource(CustomSkinTable2D::new());
    }
    app.add_event::<AnimationTagEvent>();
    acacia_animation_core::engine::checkpoints::register_domain(&mut app.world, CHECKPOINT_DOMAIN_2D, capture_2d);

    let ns = u64::from_be_bytes(*b"ACSKEL2D");
    app.schedule.upsert_system(
        Phase::LateUpdate,
        ScheduleNodeKey::new(ns, 1),
        ANIM_EVALUATE_2D_SET,
        ExecutionPlacement::AnyWorker,
        animator_2d_evaluate_system::<false>,
    );
    app.schedule
        .configure_set_order(Phase::LateUpdate, ANIM_EVALUATE_2D_SET, "AnimationCheckpointCapture");
    app.schedule.upsert_system(
        Phase::FixedUpdate,
        ScheduleNodeKey::new(ns, 2),
        ANIM_EVALUATE_2D_SET,
        ExecutionPlacement::AnyWorker,
        animator_2d_evaluate_system::<true>,
    );
}

pub struct AnimationPlugin2D;

impl Plugin for AnimationPlugin2D {
    fn build(&self, app: &mut App) {
        add_animator_tick(app);
        install_skeletal_animator(app);

        // Silently no-ops when the NodeComponentRegistry resource isn't
        // present — e.g., headless tests that don't need .node round-trip.
        if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_sprite_animator_descriptor(&mut registry);
            register_animator_2d_descriptor(&mut registry);
            register_skeleton_renderer_descriptor(&mut registry);
            register_skeleton_shadow_caster_descriptor(&mut registry);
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
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
