use super::*;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_video::{BackendId, PlaybackError, VideoError, VideoErrorCategory, VideoSurfaceId};

fn blank_event() -> FfiVideoEvent {
    FfiVideoEvent {
        entity: 0,
        dom_index: 0,
        event_type: 0,
        error_category: FfiVideoErrorCategory(0),
        error_backend: FfiVideoBackend(0),
        error_retryable: 0,
    }
}

fn world_with_event(kind: VideoEventKind) -> (World, acacia_core::Entity) {
    let mut world = World::new();
    let entity = world.spawn();
    world.insert_resource(VideoState::new());
    world
        .get_resource_mut::<VideoState>()
        .unwrap()
        .events
        .push(acacia_video::VideoEvent {
            surface: VideoSurfaceId::authored(entity, "intro"),
            dom_index: 12,
            kind,
        });
    (world, entity)
}

fn read_message(index: i32) -> String {
    let required = unsafe { acacia_video_event_message(index, std::ptr::null_mut(), 0) };
    assert!(required > 0, "message size query failed");
    let mut buf = vec![0u8; required as usize];
    let written = unsafe { acacia_video_event_message(index, buf.as_mut_ptr(), required) };
    assert_eq!(written, required);
    assert_eq!(buf[required as usize - 1], 0, "message is null terminated");
    String::from_utf8(buf[..required as usize - 1].to_vec()).expect("message is utf-8")
}

#[test]
fn read_drains_lifecycle_events() {
    let (mut world, entity) = world_with_event(VideoEventKind::Looped);
    set_world_ptr(&mut world);

    let mut out = [blank_event()];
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

#[test]
fn a_lifecycle_event_carries_no_failure() {
    let (mut world, _) = world_with_event(VideoEventKind::Started);
    set_world_ptr(&mut world);

    let mut out = [blank_event()];
    assert_eq!(
        unsafe { acacia_video_events_read(out.as_mut_ptr(), out.len() as i32) },
        1
    );
    assert_eq!(
        out[0].error_category,
        FfiVideoErrorCategory(0),
        "the unused zero is what says 'this is not a failure'"
    );
    assert_eq!(out[0].error_backend, FfiVideoBackend(0));
    assert_eq!(out[0].error_retryable, 0);
    assert_eq!(read_message(0), "", "a lifecycle event has nothing to say");

    clear_world_ptr();
}

#[test]
fn a_decode_failure_crosses_with_category_backend_and_message() {
    let error = VideoError::Decode("frame 4 rejected".to_owned());
    let (mut world, _) = world_with_event(VideoEventKind::Error(PlaybackError::decode(
        &error,
        Some(BackendId::Vulkan),
    )));
    set_world_ptr(&mut world);

    let mut out = [blank_event()];
    assert_eq!(
        unsafe { acacia_video_events_read(out.as_mut_ptr(), out.len() as i32) },
        1
    );
    assert_eq!(out[0].event_type, 3);
    assert_eq!(
        out[0].error_category,
        FfiVideoErrorCategory(VideoErrorCategory::Decode.code())
    );
    assert_eq!(
        out[0].error_backend,
        FfiVideoBackend(BackendId::Vulkan.code())
    );
    assert_eq!(
        out[0].error_retryable, 0,
        "a rejected bitstream fails again"
    );
    assert!(
        read_message(0).contains("frame 4 rejected"),
        "the text the decoder produced is no longer dropped"
    );

    clear_world_ptr();
}

#[test]
fn a_load_failure_is_retryable_and_names_no_backend() {
    let (mut world, _) = world_with_event(VideoEventKind::Error(PlaybackError::source(
        "clip.webm not found",
    )));
    set_world_ptr(&mut world);

    let mut out = [blank_event()];
    assert_eq!(
        unsafe { acacia_video_events_read(out.as_mut_ptr(), out.len() as i32) },
        1
    );
    assert_eq!(
        out[0].error_category,
        FfiVideoErrorCategory(VideoErrorCategory::Source.code())
    );
    assert_eq!(
        out[0].error_backend,
        FfiVideoBackend(0),
        "nothing was opened, so no backend produced it"
    );
    assert_eq!(out[0].error_retryable, 1);
    assert_eq!(read_message(0), "clip.webm not found");

    clear_world_ptr();
}

#[test]
fn a_short_buffer_reports_the_size_it_needs_without_writing() {
    let (mut world, _) = world_with_event(VideoEventKind::Error(PlaybackError::source("too long")));
    set_world_ptr(&mut world);

    let mut out = [blank_event()];
    assert_eq!(
        unsafe { acacia_video_events_read(out.as_mut_ptr(), out.len() as i32) },
        1
    );
    let mut buf = [0xABu8; 4];
    let required = unsafe { acacia_video_event_message(0, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(required, "too long".len() as i32 + 1);
    assert_eq!(buf, [0xAB; 4], "nothing is written into a buffer too small");

    clear_world_ptr();
}

#[test]
fn a_message_index_outside_the_last_drain_is_rejected() {
    let (mut world, _) = world_with_event(VideoEventKind::Started);
    set_world_ptr(&mut world);

    let mut out = [blank_event()];
    assert_eq!(
        unsafe { acacia_video_events_read(out.as_mut_ptr(), out.len() as i32) },
        1
    );
    assert_eq!(
        unsafe { acacia_video_event_message(1, std::ptr::null_mut(), 0) },
        -1
    );
    assert_eq!(
        unsafe { acacia_video_event_message(-1, std::ptr::null_mut(), 0) },
        -1
    );

    clear_world_ptr();
}

/// The schema declares the categories a second time so the managed side gets a
/// named enum. That copy is only worth anything while it agrees with the engine.
#[test]
fn the_generated_categories_match_the_engine_codes() {
    assert_eq!(
        FfiVideoErrorCategory(VideoErrorCategory::Source.code()),
        FfiVideoErrorCategory::SOURCE
    );
    assert_eq!(
        FfiVideoErrorCategory(VideoErrorCategory::Unsupported.code()),
        FfiVideoErrorCategory::UNSUPPORTED
    );
    assert_eq!(
        FfiVideoErrorCategory(VideoErrorCategory::Decode.code()),
        FfiVideoErrorCategory::DECODE
    );
    assert_eq!(
        FfiVideoErrorCategory(VideoErrorCategory::Empty.code()),
        FfiVideoErrorCategory::EMPTY
    );
    assert_eq!(
        FfiVideoErrorCategory(0),
        FfiVideoErrorCategory::NONE,
        "zero must stay the not-a-failure value"
    );
}

#[test]
fn the_generated_backends_match_the_engine_codes() {
    assert_eq!(
        FfiVideoBackend(BackendId::Av1Software.code()),
        FfiVideoBackend::AV1_SOFTWARE
    );
    assert_eq!(
        FfiVideoBackend(BackendId::Vulkan.code()),
        FfiVideoBackend::VULKAN
    );
    assert_eq!(
        FfiVideoBackend(BackendId::VideoToolbox.code()),
        FfiVideoBackend::VIDEO_TOOLBOX
    );
    assert_eq!(
        FfiVideoBackend(BackendId::WebCodecs.code()),
        FfiVideoBackend::WEB_CODECS
    );
    assert_eq!(FfiVideoBackend(0), FfiVideoBackend::UNKNOWN);
}
