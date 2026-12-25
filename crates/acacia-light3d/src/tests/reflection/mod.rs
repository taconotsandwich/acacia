use super::*;
#[test]
fn capture_requests_require_a_realtime_probe_and_coalesce() {
    let mut world = acacia_ecs::World::new();
    world.register_component::<ReflectionProbe>("ReflectionProbe");
    let entity = world.spawn();
    assert!(!engine::request_reflection_probe_capture(&mut world, entity));
    world.add_component(entity, ReflectionProbe::default());
    assert!(!engine::request_reflection_probe_capture(&mut world, entity));
    world.get_component_mut::<ReflectionProbe>(entity).unwrap().mode = ReflectionProbeMode::Realtime;
    assert!(engine::request_reflection_probe_capture(&mut world, entity));
    assert!(engine::request_reflection_probe_capture(&mut world, entity));
    let requests = world.remove_resource::<ReflectionProbeRequests>().unwrap();
    assert_eq!(requests.0.len(), 1);
    assert!(requests.contains(entity));
    assert!(world.get_resource::<ReflectionProbeRequests>().is_none());
    world.despawn(entity);
    assert!(!engine::request_reflection_probe_capture(&mut world, entity));
}

#[test]
fn take_requests_drains_without_removing_the_resource() {
    let mut world = acacia_ecs::World::new();
    world.register_component::<ReflectionProbe>("ReflectionProbe");
    let entity = world.spawn();
    world.add_component(
        entity,
        ReflectionProbe::default().with_mode(ReflectionProbeMode::Realtime),
    );
    assert!(engine::request_reflection_probe_capture(&mut world, entity));
    let taken = engine::take_reflection_probe_requests(&mut world);
    assert!(taken.contains(entity));
    assert!(world.get_resource::<ReflectionProbeRequests>().is_some());
    assert!(world.get_resource::<ReflectionProbeRequests>().unwrap().is_empty());
}

#[test]
fn culling_mask_round_trips_as_render_layer_mask() {
    let mut probe = ReflectionProbe::default();
    assert_eq!(probe.culling_mask(), RenderLayerMask::ALL);
    let mask = RenderLayerMask::new(0b1010_0101);
    probe.set_culling_mask(mask);
    assert_eq!(probe.culling_mask(), mask);
    let built = ReflectionProbe::default().with_culling_mask(RenderLayerMask::new(0x1234));
    assert_eq!(built.culling_mask(), RenderLayerMask::new(0x1234));
}
