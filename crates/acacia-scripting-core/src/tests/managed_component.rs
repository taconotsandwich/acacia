use super::*;

#[test]
fn the_enable_bit_is_read_for_the_component_of_one_script_type() {
    let first = ScriptTypeId::from_raw_unchecked(1);
    let second = ScriptTypeId::from_raw_unchecked(2);
    let mut world = World::new();
    let entity = world.spawn();
    let bare = world.spawn();
    attach(&mut world, entity, first, true);
    attach(&mut world, entity, second, false);
    assert_ne!(component_id(&world, first), component_id(&world, second));

    assert!(is_enabled(&world, entity, first));
    assert!(!is_enabled(&world, entity, second));
    assert!(!is_enabled(&world, bare, first));

    assert_eq!(set_enabled(&mut world, entity, second, true), Some(false));
    assert!(is_enabled(&world, entity, second));
    assert!(is_enabled(&world, entity, first));
    assert!(!is_enabled(&world, entity, ScriptTypeId::from_raw_unchecked(3)));
}
