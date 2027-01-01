use super::*;
use acacia_core::Matrix4x4;

/// Whether a world with `component` can start over, and that world.
fn start_over<C: acacia_ecs::Component>(component: C) -> (bool, World) {
    let mut world = World::new();
    world.register_component::<C>("Component");
    let entity = world.spawn();
    world.add_component(entity, component);
    let started = ComponentHistory.start_over(&mut world);
    (started, world)
}

#[test]
fn only_a_load_restarts_a_trail_and_a_probe_that_captures_the_scene() {
    assert!(!start_over(TrailRenderer::default()).0);
    let mut probe = ReflectionProbe::default();
    assert!(start_over(probe.clone()).0);
    probe.set_mode(ReflectionProbeMode::Realtime);
    assert!(!start_over(probe).0);
}

#[test]
fn only_a_load_restarts_instances() {
    let mut many = InstancedMeshRenderer::default();
    assert!(start_over(many.clone()).0);
    many.set_transforms(&[Matrix4x4::IDENTITY]).unwrap();
    assert!(!start_over(many).0);
}

#[test]
fn a_level_of_detail_is_chosen_anew() {
    let (started, world) = start_over(LodIndex(2));
    assert!(started);
    let mut chosen = 0;
    world.for_each_instance::<LodIndex>(IncludeInactive, |_, _| chosen += 1);
    assert_eq!(chosen, 0);
}
