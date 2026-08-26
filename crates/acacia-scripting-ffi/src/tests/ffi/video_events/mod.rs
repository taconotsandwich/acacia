use super::*;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

#[test]
fn read_drains_lifecycle_events() {
    let mut world = World::new();
    let entity = world.spawn();
    world.insert_resource(VideoState::new());
    world
        .get_resource_mut::<VideoState>()
        .unwrap()
        .events
        .push(acacia_video::VideoEvent {
            surface: acacia_video::VideoSurfaceId::authored(entity, "intro"),
            dom_index: 12,
            kind: VideoEventKind::Looped,
        });
    set_world_ptr(&mut world);

    let mut out = [FfiVideoEvent {
        entity: 0,
        dom_index: 0,
        event_type: 0,
    }];
    let count = unsafe { acacia_video_events_read(out.as_mut_ptr(), out.len() as i32) };
    assert_eq!(count, 1);
    assert_eq!(out[0].entity, FfiEntity::from(entity).0);
    assert_eq!(out[0].dom_index, 12);
    assert_eq!(out[0].event_type, 2);
    assert_eq!(
        unsafe { acacia_video_events_read(out.as_mut_ptr(), out.len() as i32) },
        0,
        "events are drained"
    );

    clear_world_ptr();
}
