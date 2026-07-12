use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;

use super::*;

#[test]
#[cfg(feature = "acacia-physics3d")]
fn collision_event_kind_3d_encoding() {
    use acacia_physics3d::events::CollisionEventKind3D;

    assert_eq!(
        super::dispatch::collision_event_kind_3d_to_u8(CollisionEventKind3D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::collision_event_kind_3d_to_u8(CollisionEventKind3D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::collision_event_kind_3d_to_u8(CollisionEventKind3D::Exit),
        2
    );
}

#[test]
#[cfg(feature = "acacia-physics2d")]
fn collision_event_kind_2d_encoding() {
    use acacia_physics2d::events::CollisionEventKind2D;

    assert_eq!(
        super::dispatch::collision_event_kind_2d_to_u8(CollisionEventKind2D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::collision_event_kind_2d_to_u8(CollisionEventKind2D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::collision_event_kind_2d_to_u8(CollisionEventKind2D::Exit),
        2
    );
}

#[test]
#[cfg(feature = "acacia-physics3d")]
fn trigger_event_kind_3d_encoding() {
    use acacia_physics3d::events::TriggerEventKind3D;

    assert_eq!(
        super::dispatch::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_3d_to_u8(TriggerEventKind3D::Exit),
        2
    );
}

#[test]
#[cfg(feature = "acacia-physics2d")]
fn trigger_event_kind_2d_encoding() {
    use acacia_physics2d::events::TriggerEventKind2D;

    assert_eq!(
        super::dispatch::trigger_event_kind_2d_to_u8(TriggerEventKind2D::Enter),
        0
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_2d_to_u8(TriggerEventKind2D::Stay),
        1
    );
    assert_eq!(
        super::dispatch::trigger_event_kind_2d_to_u8(TriggerEventKind2D::Exit),
        2
    );
}

unsafe extern "C" fn unexpected_dispatch(_packet: *mut u8, _packet_len: u32) -> u32 {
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
    dispatch_collision_events_3d(&mut world_with_dispatcher());
}

#[test]
fn dispatch_trigger_events_3d_noop_without_physics_world() {
    dispatch_trigger_events_3d(&mut world_with_dispatcher());
}

#[test]
fn dispatch_collision_events_2d_noop_without_physics_world() {
    dispatch_collision_events_2d(&mut world_with_dispatcher());
}

#[test]
fn dispatch_trigger_events_2d_noop_without_physics_world() {
    dispatch_trigger_events_2d(&mut world_with_dispatcher());
}
