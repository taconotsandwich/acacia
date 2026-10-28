use super::*;
#[test]
fn capture_requests_require_a_realtime_probe_and_coalesce() {
    let mut world = acacia_ecs::World::new();
    world.register_component::<ReflectionProbe>("ReflectionProbe");
    let entity = world.spawn();
    assert!(!ReflectionProbe::request_capture(&mut world, entity));
    world.add_component(entity, ReflectionProbe::default());
    assert!(!ReflectionProbe::request_capture(&mut world, entity));
    world
        .get_component_mut::<ReflectionProbe>(entity)
        .unwrap()
        .mode = ReflectionProbeMode::Realtime;
    assert!(ReflectionProbe::request_capture(&mut world, entity));
    assert!(ReflectionProbe::request_capture(&mut world, entity));
    let requests = world.remove_resource::<ReflectionProbeRequests>().unwrap();
    assert_eq!(requests.0.len(), 1);
    assert!(requests.contains(entity));
    assert!(world.get_resource::<ReflectionProbeRequests>().is_none());
    world.despawn(entity);
    assert!(!ReflectionProbe::request_capture(&mut world, entity));
}
