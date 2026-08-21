use super::*;

fn resolve_nothing(_world: &World, _entity: Entity) -> Option<Handle<Sprite>> {
    None
}

#[test]
fn registering_the_same_id_replaces_instead_of_duplicating() {
    let mut registry = EffectiveSpriteRegistry::new();
    let contributor = EffectiveSpriteContributor::new(
        "test",
        ComponentTypeId::of::<crate::renderer::SpriteRenderer>(),
        resolve_nothing,
    );
    registry.register(contributor);
    registry.register(contributor);

    assert!(registry.contains("test"));
    assert_eq!(registry.iter().count(), 1);
}
