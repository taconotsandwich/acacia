use super::*;
use crate::{Active, IncludeInactive};

#[test]
fn registered_tags_match_exactly_or_by_ancestor() {
    let registry =
        TagRegistry::new(["Actor.Enemy.Boss", "Actor.Enemyish", "Quest.Target"]).unwrap();
    let tags = Tags::from_names(
        &registry,
        ["Actor.Enemy.Boss", "Quest.Target", "Quest.Target"],
    )
    .unwrap();
    assert_eq!(tags.iter().count(), 2);
    let enemy = registry.resolve("Actor.Enemy").unwrap();
    assert!(!tags.has_tag(enemy));
    assert!(tags.has_tag_or_descendant(enemy, &registry));
    assert!(!tags.has_tag_or_descendant(registry.resolve("Actor.Enemyish").unwrap(), &registry));
    for (mode, matching, expected) in [
        (TagQueryMode::Any, TagMatch::Exact, true),
        (TagQueryMode::All, TagMatch::Exact, false),
        (TagQueryMode::All, TagMatch::Descendants, true),
        (TagQueryMode::None, TagMatch::Exact, false),
    ] {
        let query =
            TagQuery::from_names(&registry, ["Actor.Enemy", "Quest.Target"], mode, matching)
                .unwrap();
        assert_eq!(query.matches(&tags, &registry), expected);
    }
    assert!(Tags::from_names(&registry, ["Typo"]).is_err());
    assert!(TagRegistry::new(["Actor..Enemy"]).is_err());
    assert!(TagRegistry::new(["Enemy", "Enemy"]).is_err());
}

#[test]
fn registry_changes_preserve_retained_ids_and_never_reuse_removed_ids() {
    let registry = TagRegistry::new(["Enemy", "Removed"]).unwrap();
    let enemy = registry.resolve("Enemy").unwrap();
    let removed = registry.resolve("Removed").unwrap();
    let updated = registry.reconfigured(["Added", "Enemy"]).unwrap();
    assert_eq!(updated.resolve("Enemy").unwrap(), enemy);
    assert_eq!(updated.name(removed), None);
    assert_ne!(updated.resolve("Added").unwrap(), removed);
}

#[test]
fn tag_search_respects_activity_without_changing_membership() {
    let mut world = World::new();
    world.insert_resource(TagRegistry::new(["Enemy.Boss"]).unwrap());
    let entity = world.spawn();
    world.set_tags(entity, ["Enemy.Boss"]).unwrap();
    let query = TagQuery::from_names(
        &world.resource::<TagRegistry>(),
        ["Enemy"],
        TagQueryMode::Any,
        TagMatch::Descendants,
    )
    .unwrap();
    assert_eq!(
        world.entities_with_tags(Active, &query).collect::<Vec<_>>(),
        [entity]
    );
    world.set_component_enabled::<Tags>(entity, false);
    assert_eq!(world.entities_with_tags(Active, &query).count(), 0);
    assert_eq!(world.entities_with_tags(IncludeInactive, &query).count(), 1);
    world.set_component_enabled::<Tags>(entity, true);
    world.set_active(entity, false);
    assert_eq!(world.entities_with_tags(Active, &query).count(), 0);
    assert_eq!(world.entities_with_tags(IncludeInactive, &query).count(), 1);
}
