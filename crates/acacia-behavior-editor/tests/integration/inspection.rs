use super::provider;
use acacia_behavior::inspection::BEHAVIOR_INSPECTION_DOMAIN;
use acacia_ecs::World;

fn inspector() -> Box<dyn acacia_editor_runtime::InspectionProvider> {
    provider(BEHAVIOR_INSPECTION_DOMAIN)
}

#[test]
fn a_world_without_brains_has_nothing_to_report() {
    let mut world = World::new();
    let entity = world.spawn();
    world.assign_id(entity);

    assert_eq!(inspector().capture(&world, &[]), Ok(Vec::new()));
}
