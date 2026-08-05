use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, FfiVideoEvent};
use acacia_video::{VideoEventKind, VideoState};

const _: () = {
    assert!(std::mem::size_of::<FfiVideoEvent>() == 16);
    assert!(std::mem::offset_of!(FfiVideoEvent, entity) == 0);
    assert!(std::mem::offset_of!(FfiVideoEvent, dom_index) == 8);
    assert!(std::mem::offset_of!(FfiVideoEvent, event_type) == 12);
};

fn event_type(kind: &VideoEventKind) -> u8 {
    match kind {
        VideoEventKind::Started => 0,
        VideoEventKind::Ended => 1,
        VideoEventKind::Looped => 2,
        VideoEventKind::Error(_) => 3,
    }
}

/// Drain queued video lifecycle events.
///
/// # Safety
///
/// `out_events` must point to `out_capacity` writable events when capacity is
/// greater than zero. The function drains the events it copies.
#[no_mangle]
pub unsafe extern "C" fn acacia_video_events_read(
    out_events: *mut FfiVideoEvent,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 || (out_events.is_null() && out_capacity > 0) {
        set_last_error("invalid video event output buffer");
        return -1;
    }
    if out_capacity == 0 {
        return 0;
    }

    with_world_mut(|world| {
        let Some(state) = world.get_resource_mut::<VideoState>() else {
            return 0;
        };
        let count = (out_capacity as usize).min(state.events.len());
        for (index, event) in state.events.drain(0..count).enumerate() {
            let ffi = FfiVideoEvent {
                entity: FfiEntity::from(event.entity).0,
                dom_index: event.dom_index,
                event_type: event_type(&event.kind),
            };
            unsafe {
                out_events.add(index).write(ffi);
            }
        }
        count as i32
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        -1
    })
}

#[cfg(test)]
mod tests {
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
                entity,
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
}
