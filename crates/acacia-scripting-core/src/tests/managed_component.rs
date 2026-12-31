use super::*;

#[test]
fn the_enable_bit_is_read_for_the_resolved_component_of_one_script_type() {
    let first = ScriptTypeId::from_raw_unchecked(1);
    let second = ScriptTypeId::from_raw_unchecked(2);
    let mut world = World::new();
    let entity = world.spawn();
    let bare = world.spawn();
    attach(&mut world, entity, first, true);
    attach(&mut world, entity, second, false);
    let first_component = component_id(&world, first).unwrap();
    let second_component = component_id(&world, second).unwrap();
    assert_ne!(first_component, second_component);

    assert!(is_component_enabled(&world, entity, first_component));
    assert!(!is_component_enabled(&world, entity, second_component));
    assert!(!is_component_enabled(&world, bare, first_component));
    for script_type in [first, second] {
        let component = component_id(&world, script_type).unwrap();
        assert_eq!(
            is_enabled(&world, entity, script_type),
            is_component_enabled(&world, entity, component)
        );
    }

    assert_eq!(set_enabled(&mut world, entity, second, true), Some(false));
    assert!(is_component_enabled(&world, entity, second_component));
    assert!(!is_enabled(&world, entity, ScriptTypeId::from_raw_unchecked(3)));
}
