use acacia_core::PhysicsEventPhase;
use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;

#[test]
fn physics_event_phase_encoding() {
    assert_eq!(PhysicsEventPhase::Enter as u8, 0);
    assert_eq!(PhysicsEventPhase::Stay as u8, 1);
    assert_eq!(PhysicsEventPhase::Exit as u8, 2);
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
fn dispatch_collision_events_2d_noop_without_physics_world() {
    super::dispatch_collision_events_2d(&mut world_with_dispatcher());
}

#[test]
fn dispatch_trigger_events_2d_noop_without_physics_world() {
    super::dispatch_trigger_events_2d(&mut world_with_dispatcher());
}
