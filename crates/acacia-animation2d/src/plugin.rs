//! `Animation2DPlugin` — the 2D animation domain's registration surface.
//!
//! Registers the `Animator2D` component, its `.node` descriptor, the
//! `.acaciadata` animation loader, the `Phase::Update` tick, and the
//! effective-sprite override that lets `acacia-render2d`'s collect step draw
//! the resolved frame. Data-only: no GPU dependency, so headless and server
//! builds install it exactly like `SpritePlugin`.

use acacia_app::{App, Plugin};
use acacia_core::{Entity, TypedComponentTypeId};
use acacia_ecs::world::World;
use acacia_ecs::Phase;
use acacia_loader::{AssetServer, Handle};
use acacia_node::NodeComponentRegistry;
use acacia_render2d::effective_sprite::{
    EffectiveSpriteContributor, EffectiveSpriteRegistry, ResolveEffectiveSprite,
};
use acacia_render2d::sprite_asset::Sprite;

use crate::animator::{animator2d_tick_system, Animator2D};
use crate::loader::AnimationClip2DLoader;
use crate::node_descriptors::register_animator2d_descriptor;

/// Id this crate registers its effective-sprite override under. Stable so a
/// double-installed plugin replaces rather than duplicates.
pub const ANIMATOR2D_OVERRIDE_ID: &str = "acacia-animation2d::Animator2D";

/// Sprite the entity's `Animator2D` resolves for the current playhead, or
/// `None` when the entity has no animator, the clip has not loaded, or the
/// clip has no frames — in which case the authored sprite is drawn.
pub fn animator2d_effective_sprite(world: &World, entity: Entity) -> Option<Handle<Sprite>> {
    world.get_component::<Animator2D>(entity)?.current_sprite()
}

/// Register the `Animator2D` override into `world`'s
/// [`EffectiveSpriteRegistry`], creating the resource when absent so plugin
/// install order does not matter.
pub fn register_animator2d_effective_sprite(app: &mut App) {
    if app
        .world
        .get_resource::<EffectiveSpriteRegistry>()
        .is_none()
    {
        app.add_resource(EffectiveSpriteRegistry::new());
    }
    let resolve: ResolveEffectiveSprite = animator2d_effective_sprite;
    app.world
        .resource_mut::<EffectiveSpriteRegistry>()
        .register(EffectiveSpriteContributor::new(
            ANIMATOR2D_OVERRIDE_ID,
            TypedComponentTypeId::<Animator2D>::of().raw(),
            resolve,
        ));
}

pub struct Animation2DPlugin;

impl Plugin for Animation2DPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<Animator2D>("Animator2D");

        // Silently no-ops when the NodeComponentRegistry resource isn't
        // present — e.g., headless tests that don't need .node round-trip.
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_animator2d_descriptor(registry);
        }

        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        app.world
            .resource_mut::<AssetServer>()
            .register_loader(AnimationClip2DLoader);

        register_animator2d_effective_sprite(app);

        // The tick only writes its own component — no cross-system hazards.
        app.schedule
            .add_system_to_set(Phase::Update, "Animator2DTick", animator2d_tick_system);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installing_twice_keeps_one_effective_sprite_override() {
        let mut app = App::new();
        app.add_plugin(Animation2DPlugin);
        app.add_plugin(Animation2DPlugin);

        let registry = app.world.resource::<EffectiveSpriteRegistry>();
        assert!(registry.contains(ANIMATOR2D_OVERRIDE_ID));
        assert_eq!(registry.iter().count(), 1);
    }

    #[test]
    fn override_resolves_the_animators_current_frame() {
        use crate::clip::{AnimationClip2D, PlaybackDirection};
        use acacia_core::AssetId;

        let mut app = App::new();
        app.add_plugin(Animation2DPlugin);

        let frames: Vec<Handle<Sprite>> = (0..2)
            .map(|_| Handle::<Sprite>::new(AssetId::new()))
            .collect();
        let second = frames[1].id();
        let clip = Handle::<AnimationClip2D>::new(AssetId::new());
        assert!(clip.set_loading());
        assert!(clip.set_loaded(AnimationClip2D {
            frames,
            frame_offsets: vec![0.0, 0.25, 0.5],
            repeat_count: 0,
            direction: PlaybackDirection::Forward,
        }));

        let entity = app.world.spawn();
        let mut animator = Animator2D::new(clip);
        animator.seek(0.30);
        app.world.add_component(entity, animator);

        assert_eq!(
            animator2d_effective_sprite(&app.world, entity).map(|handle| handle.id()),
            Some(second)
        );
        let bare = app.world.spawn();
        assert!(animator2d_effective_sprite(&app.world, bare).is_none());
    }
}
