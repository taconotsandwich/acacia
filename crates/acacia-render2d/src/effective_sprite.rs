//! Registry through which a package that owns 2D animation overrides the
//! sprite a `SpriteRenderer2D` entity draws this frame.
//!
//! The collect step and the atlas upload bridge both need the *effective*
//! sprite, not the authored one. The component that supplies it
//! (`Animator2D`) lives in `acacia-animation2d`, which depends on this crate
//! for [`crate::sprite_asset::Sprite`] — so the resolution is registered
//! downward as a static callback instead of `acacia-render2d` naming the
//! component. Same shape as [`crate::render_feature::Render2DDrawRegistry`].
//!
//! The authored `SpriteRenderer2D::sprite` is never mutated: a contributor
//! returning `None` (or no contributor at all) leaves the authored handle in
//! place, so editor preview and gameplay scripts still read the authored
//! frame.

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use acacia_loader::Handle;

use crate::sprite_asset::Sprite;

/// Resolves the sprite `entity` draws this frame. `None` falls back to the
/// authored `SpriteRenderer2D::sprite`.
pub type ResolveEffectiveSprite = fn(&World, Entity) -> Option<Handle<Sprite>>;

/// One package's effective-sprite override.
///
/// `component` is the marker the collect walk tests per archetype table, so a
/// world without the component pays a single table-level check.
#[derive(Clone, Copy, Debug)]
pub struct EffectiveSpriteContributor {
    id: &'static str,
    component: ComponentTypeId,
    resolve: ResolveEffectiveSprite,
}

impl EffectiveSpriteContributor {
    pub const fn new(
        id: &'static str,
        component: ComponentTypeId,
        resolve: ResolveEffectiveSprite,
    ) -> Self {
        Self {
            id,
            component,
            resolve,
        }
    }

    pub const fn id(&self) -> &'static str {
        self.id
    }

    pub const fn component(&self) -> ComponentTypeId {
        self.component
    }

    pub fn resolve(&self, world: &World, entity: Entity) -> Option<Handle<Sprite>> {
        (self.resolve)(world, entity)
    }
}

/// Startup-built registry of effective-sprite overrides.
#[derive(Default)]
pub struct EffectiveSpriteRegistry {
    contributors: Vec<EffectiveSpriteContributor>,
}

impl acacia_ecs::Resource for EffectiveSpriteRegistry {}

impl EffectiveSpriteRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert `contributor`, replacing any earlier registration with the same
    /// id so a plugin added twice cannot resolve twice.
    pub fn register(&mut self, contributor: EffectiveSpriteContributor) {
        if let Some(existing) = self
            .contributors
            .iter_mut()
            .find(|existing| existing.id == contributor.id)
        {
            *existing = contributor;
        } else {
            self.contributors.push(contributor);
        }
    }

    pub fn contains(&self, id: &str) -> bool {
        self.contributors
            .iter()
            .any(|contributor| contributor.id == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &EffectiveSpriteContributor> {
        self.contributors.iter()
    }
}

/// Contributors whose marker component is present in `table`, written into
/// `active` (cleared first) so the per-entity walk never allocates.
pub(crate) fn select_for_table(
    contributors: &[EffectiveSpriteContributor],
    table: &acacia_ecs::archetype::ArchetypeTable,
    active: &mut Vec<EffectiveSpriteContributor>,
) {
    active.clear();
    active.extend(
        contributors
            .iter()
            .filter(|contributor| table.has_component(contributor.component))
            .copied(),
    );
}

/// First override that resolves for `entity`, or `None` when every
/// contributor declines.
pub(crate) fn resolve_effective_sprite(
    active: &[EffectiveSpriteContributor],
    world: &World,
    entity: Entity,
) -> Option<Handle<Sprite>> {
    active
        .iter()
        .find_map(|contributor| contributor.resolve(world, entity))
}

/// Copy the world's registered contributors into `out` (cleared first), so a
/// walk holding `&mut World` never keeps the resource borrow alive and the
/// per-frame scratch keeps its capacity. Leaves `out` empty when no package
/// registered an override.
pub(crate) fn snapshot_into(world: &World, out: &mut Vec<EffectiveSpriteContributor>) {
    out.clear();
    if let Some(registry) = world.get_resource::<EffectiveSpriteRegistry>() {
        out.extend(registry.iter().copied());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve_nothing(_world: &World, _entity: Entity) -> Option<Handle<Sprite>> {
        None
    }

    #[test]
    fn registering_the_same_id_replaces_instead_of_duplicating() {
        let mut registry = EffectiveSpriteRegistry::new();
        let contributor = EffectiveSpriteContributor::new(
            "test",
            ComponentTypeId::of::<crate::renderer::SpriteRenderer2D>(),
            resolve_nothing,
        );
        registry.register(contributor);
        registry.register(contributor);

        assert!(registry.contains("test"));
        assert_eq!(registry.iter().count(), 1);
    }
}
