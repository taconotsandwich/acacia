use super::*;

#[test]
fn clock_advances_past_zero() {
    let mut clock = ReplicationClock::new();
    assert_eq!(clock.current(), 0);
    assert_eq!(clock.advance(), 1);
    assert_eq!(clock.advance(), 2);
    assert_eq!(clock.current(), 2);
}

#[test]
fn clock_wrap_skips_zero() {
    let mut clock = ReplicationClock { tick: u32::MAX - 1 };

    assert_eq!(clock.advance(), u32::MAX);
    assert_eq!(clock.advance(), 1);
}

#[test]
fn ticks_are_stable_per_entity_and_component() {
    let mut ticks = ReplicationTicks::new();
    let component = ComponentTypeId::from_raw_unchecked(7);
    let first = Entity::new(1, 1);
    let second = Entity::new(2, 1);

    ticks.mark_changed(first, component, 10);
    ticks.mark_changed(second, component, 20);

    assert_eq!(ticks.get(first, component), 10);
    assert_eq!(ticks.get(second, component), 20);
}

#[test]
fn dead_entity_ticks_are_removed_without_touching_live_entities() {
    let mut ticks = ReplicationTicks::new();
    let component = ComponentTypeId::from_raw_unchecked(7);
    let dead = Entity::new(1, 1);
    let live = Entity::new(2, 1);
    ticks.mark_changed(dead, component, 10);
    ticks.mark_changed(live, component, 20);

    ticks.retain_membership(&HashSet::from([(live, component)]));

    assert_eq!(ticks.get(dead, component), 0);
    assert_eq!(ticks.get(live, component), 20);
}

#[test]
fn removed_component_tick_is_pruned_from_live_entity() {
    let mut ticks = ReplicationTicks::new();
    let entity = Entity::new(1, 1);
    let retained = ComponentTypeId::from_raw_unchecked(7);
    let removed = ComponentTypeId::from_raw_unchecked(8);
    ticks.mark_changed(entity, retained, 10);
    ticks.mark_changed(entity, removed, 20);

    ticks.retain_membership(&HashSet::from([(entity, retained)]));

    assert_eq!(ticks.get(entity, retained), 10);
    assert_eq!(ticks.get(entity, removed), 0);
}
