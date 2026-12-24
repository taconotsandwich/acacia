//! `AnimationPlugin2D` — the 2D animation domain's registration surface.
//!
//! Registers the `SpriteAnimator` component, its `.node` descriptor, the
//! `.acaciadata` animation loader, the `Phase::Update` tick, and the
//! effective-sprite override that lets `acacia-render2d`'s collect step draw
//! the resolved frame. Data-only: no GPU dependency, so headless and server
//! builds install it exactly like `SpritePlugin`.

use acacia_app::{App, Plugin};
use acacia_core::{Entity, TypedComponentTypeId};
use acacia_ecs::world::World;
use acacia_ecs::{Active, Phase};
use acacia_inspection::{InspectionProviderFactory, register_provider};
use acacia_loader::{AssetServer, Handle};
use acacia_node::NodeComponentRegistry;
use acacia_render2d::effective_sprite::{EffectiveSpriteContributor, EffectiveSpriteRegistry, ResolveEffectiveSprite};
use acacia_render2d::sprite_asset::Sprite;

use crate::animator::{SpriteAnimator, SpriteAnimatorFinishedEvent, sprite_animator_tick_system};
use crate::loader::SpriteAnimationClipLoader;
use crate::node_descriptors::register_sprite_animator_descriptor;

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

/// The animator and the tick that moves it, which is all a world playing clips it
/// already holds needs.
pub(crate) fn add_animator_tick(app: &mut App) {
    app.world.register_component::<SpriteAnimator>("SpriteAnimator");
    app.world.register_event::<SpriteAnimatorFinishedEvent>();
    // The tick only writes its own component — no cross-system hazards.
    app.schedule
        .add_system_to_set(Phase::Update, "SpriteAnimatorTick", sprite_animator_tick_system);
}

pub struct AnimationPlugin2D;

impl Plugin for AnimationPlugin2D {
    fn build(&self, app: &mut App) {
        add_animator_tick(app);

        // Silently no-ops when the NodeComponentRegistry resource isn't
        // present — e.g., headless tests that don't need .node round-trip.
        if let Some(mut registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_sprite_animator_descriptor(&mut registry);
        }

        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        app.world
            .resource_mut::<AssetServer>()
            .register_loader(SpriteAnimationClipLoader);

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
