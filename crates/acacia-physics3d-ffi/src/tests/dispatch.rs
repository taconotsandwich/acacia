use acacia_ecs::world::World;
use acacia_physics3d::events::{CollisionEventKind3D, TriggerEventKind3D};
use acacia_scripting_core::dispatch::ScriptDispatcher;

#[test]
fn collision_event_kind_3d_encoding() {
    assert_eq!(
        super::collision_event_kind_3d_to_u8(CollisionEventKind3D::Enter),
        0
    );
    assert_eq!(
        super::collision_event_kind_3d_to_u8(CollisionEventKind3D::Stay),
        1
    );
    assert_eq!(
        super::collision_event_kind_3d_to_u8(CollisionEventKind3D::Exit),
        2
    );
}

#[test]
fn trigger_event_kind_3d_encoding() {
    assert_eq!(
        super::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Enter),
        0
    );
    assert_eq!(
        super::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Stay),
        1
    );
    assert_eq!(
        super::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Exit),
        2
    );
}

extern "C" fn unexpected_dispatch(_packet: *mut u8, _packet_len: u32) -> u32 {
    u32::MAX
}

fn world_with_dispatcher() -> World {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(unexpected_dispatch),
    });
    world
}

#[test]
fn dispatch_collision_events_3d_noop_without_physics_world() {
    super::dispatch_collision_events_3d(&mut world_with_dispatcher());
}

#[test]
fn dispatch_trigger_events_3d_noop_without_physics_world() {
    super::dispatch_trigger_events_3d(&mut world_with_dispatcher());
}
