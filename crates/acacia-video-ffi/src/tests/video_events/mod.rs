use crate::acacia_video_surface_token;
use crate::ffi_types::{FfiVideoBackend, FfiVideoErrorCategory, FfiVideoEventKind};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_events::{
    ArenaReader, DRAIN_FLAG_ADVANCE_CURSOR, EngineEventQueue, EventBlock, EventId, EventPhase, FfiEngineEvent,
    FfiEngineEventBatchInfo,
};
use acacia_ffi_abi::Out;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::events::acacia_events_drain;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::status::StatusCode;
use acacia_video::{
    BackendId, VideoError, VideoErrorCategory, VideoEvent, VideoEventKind, VideoPlaybackError, VideoState,
    VideoSurfaceId, VideoSurfaceToken, flush_video_events, publish_video_event_to_queue, video_event_spec,
};

fn token_for(entity: Entity, id: &str) -> u64 {
    let ffi = FfiEntity::from(entity).0;
    // SAFETY: `id` points to `id.len()` valid UTF-8 bytes for this call.
    unsafe { acacia_video_surface_token(ffi, id.as_ptr(), id.len() as i32) }
}

fn world_with_events(events: impl IntoIterator<Item = (VideoSurfaceId, u32, VideoEventKind)>) -> World {
    let mut world = World::new();
    let mut queue = EngineEventQueue::new();
    for (surface, generation, kind) in events {
        publish_video_event_to_queue(
            &mut queue,
            &VideoEvent {
                surface,
                generation,
                kind,
            },
        );
    }
    world.insert_resource(queue);
    world
}

fn drain_video_events() -> (Vec<FfiEngineEvent>, Vec<u8>) {
    let mut out = [FfiEngineEvent::default(); 32];
    let mut arena = vec![0u8; 4096];
    let mut info = FfiEngineEventBatchInfo::default();
    // SAFETY: `out` has 32 writable `FfiEngineEvent` slots and `arena` has 4096 writable bytes.
    let status = unsafe {
        acacia_events_drain(
            EventBlock::VIDEO_NET_MASK,
            0,
            0,
            DRAIN_FLAG_ADVANCE_CURSOR,
            out.as_mut_ptr(),
            out.len() as i32,
            arena.as_mut_ptr(),
            arena.len() as i32,
            Out::from(&mut info),
        )
    };
    assert_eq!(status, StatusCode::Ok, "last error: {}", peek_last_error());
    let events = out[..info.read_count as usize].to_vec();
    arena.truncate(info.arena_written as usize);
    (events, arena)
}

#[test]
fn read_drains_lifecycle_events_through_engine_queue() {
    let entity = Entity::new(4, 1);
    let surface = VideoSurfaceId::authored(entity, "intro");
    let mut world = world_with_events([(surface, 3, VideoEventKind::Looped)]);
    enter_world(&mut world, |_| {
        let (events, arena) = drain_video_events();
        assert_eq!(events.len(), 1);
        assert!(arena.is_empty());
        let evt = events[0];
        assert_eq!(evt.event_id, EventId::VIDEO_LOOPED.value());
        assert_eq!(evt.phase, EventPhase::End as u8);
        assert_eq!(evt.source_entity, FfiEntity::from(entity).0);
        assert_eq!(evt.source_id, token_for(entity, "intro"));
        assert_eq!(evt.flags, 1);
        assert_eq!(evt.u32_0, 3);
        assert_eq!(evt.u32_1, 0);
        assert_eq!(evt.u32_2, 0);
        assert_eq!(evt.u32_3, 0);

        let (again, _) = drain_video_events();
        assert!(again.is_empty(), "cursor advance drains events cleanly");
    })
    .expect("no world is bound");
}

#[test]
fn a_decode_failure_crosses_with_category_backend_and_message() {
    let entity = Entity::new(5, 1);
    let surface = VideoSurfaceId::authored(entity, "clip");
    let error = VideoError::Decode("frame 4 rejected".to_owned());
    let mut world = world_with_events([(
        surface,
        2,
        VideoEventKind::Error(acacia_video::engine::video_playback_error_decode(
            &error,
            Some(BackendId::Vulkan),
        )),
    )]);
    enter_world(&mut world, |_| {
        let (events, arena) = drain_video_events();
        assert_eq!(events.len(), 1);
        let evt = events[0];
        assert_eq!(evt.event_id, EventId::VIDEO_ERROR.value());
        assert_eq!(evt.phase, EventPhase::Cancel as u8);
        assert_eq!(evt.u32_0, 2);
        assert_eq!(
            evt.u32_1,
            u32::from(acacia_video::engine::video_error_category_code(
                VideoErrorCategory::Decode
            ))
        );
        assert_eq!(evt.u32_2, u32::from(BackendId::Vulkan.code()));
        assert_eq!(evt.u32_3, 0, "a rejected bitstream fails again");
        let payload = &arena[evt.payload_offset as usize..(evt.payload_offset + evt.payload_len) as usize];
        let mut reader = ArenaReader::new(payload);
        let message = reader.read_str().expect("error message in arena");
        assert!(
            message.contains("frame 4 rejected"),
            "the decoder error text must cross intact: {message}"
        );
    })
    .expect("no world is bound");
}

#[test]
fn stalled_coalesces_per_surface_while_discrete_events_preserve_order() {
    let entity = Entity::new(6, 1);
    let surface = VideoSurfaceId::authored(entity, "stream");
    let mut world = world_with_events([
        (surface.clone(), 1, VideoEventKind::SourceLoading),
        (surface.clone(), 1, VideoEventKind::Stalled),
        (surface.clone(), 1, VideoEventKind::Stalled),
        (surface, 1, VideoEventKind::Started),
    ]);
    enter_world(&mut world, |_| {
        let (events, _) = drain_video_events();
        let ids: Vec<u16> = events.iter().map(|e| e.event_id).collect();
        assert_eq!(
            ids,
            vec![
                EventId::VIDEO_SOURCE_LOADING.value(),
                EventId::VIDEO_STALLED.value(),
                EventId::VIDEO_STARTED.value(),
            ]
        );
    })
    .expect("no world is bound");
}

#[test]
fn positional_surface_marks_stability_flag_zero() {
    let entity = Entity::new(7, 1);
    let surface = VideoSurfaceId::positional(entity, 12);
    let mut world = world_with_events([(surface, 1, VideoEventKind::Started)]);
    enter_world(&mut world, |_| {
        let (events, _) = drain_video_events();
        assert_eq!(events.len(), 1);
        assert_ne!(events[0].source_id, 0);
        assert_eq!(events[0].flags, 0);
        assert_ne!(events[0].source_id, token_for(entity, "12"));
    })
    .expect("no world is bound");
}

#[test]
fn flush_video_events_populates_both_ecs_events_and_engine_queue() {
    let mut world = World::new();
    world.insert_resource(EngineEventQueue::new());
    let mut state = VideoState::new();
    let entity = Entity::new(9, 1);
    let id = VideoSurfaceId::authored(entity, "intro");
    state.raise(&id, VideoEventKind::Ready);
    world.insert_resource(state);
    flush_video_events(&mut world);
    world.swap_events();

    let ecs_events: Vec<VideoEvent> = world
        .read_events::<VideoEvent>()
        .map(|s| s.to_vec())
        .unwrap_or_default();
    assert_eq!(ecs_events.len(), 1);
    assert_eq!(ecs_events[0].kind, VideoEventKind::Ready);

    enter_world(&mut world, |_| {
        let (drained, _) = drain_video_events();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].event_id, EventId::VIDEO_READY.value());
    })
    .expect("no world is bound");
}

#[test]
fn the_generated_categories_match_the_engine_codes() {
    assert_eq!(
        FfiVideoErrorCategory(acacia_video::engine::video_error_category_code(
            VideoErrorCategory::Source
        )),
        FfiVideoErrorCategory::SOURCE
    );
    assert_eq!(
        FfiVideoErrorCategory(acacia_video::engine::video_error_category_code(
            VideoErrorCategory::Unsupported
        )),
        FfiVideoErrorCategory::UNSUPPORTED
    );
    assert_eq!(
        FfiVideoErrorCategory(acacia_video::engine::video_error_category_code(
            VideoErrorCategory::Decode
        )),
        FfiVideoErrorCategory::DECODE
    );
    assert_eq!(
        FfiVideoErrorCategory(acacia_video::engine::video_error_category_code(
            VideoErrorCategory::Empty
        )),
        FfiVideoErrorCategory::EMPTY
    );
    assert_eq!(
        FfiVideoErrorCategory(acacia_video::engine::video_error_category_code(
            VideoErrorCategory::Presentation
        )),
        FfiVideoErrorCategory::PRESENTATION
    );
    assert_eq!(
        FfiVideoErrorCategory(acacia_video::engine::video_error_category_code(
            VideoErrorCategory::Capacity
        )),
        FfiVideoErrorCategory::CAPACITY
    );
    assert_eq!(FfiVideoErrorCategory(0), FfiVideoErrorCategory::NONE);
}

#[test]
fn the_generated_event_types_and_table_specs_match_the_engine_codes() {
    for (kind, generated, expected_id, expected_phase) in [
        (
            VideoEventKind::Started,
            FfiVideoEventKind::STARTED,
            EventId::VIDEO_STARTED,
            EventPhase::Start,
        ),
        (
            VideoEventKind::Ended,
            FfiVideoEventKind::ENDED,
            EventId::VIDEO_ENDED,
            EventPhase::End,
        ),
        (
            VideoEventKind::Looped,
            FfiVideoEventKind::LOOPED,
            EventId::VIDEO_LOOPED,
            EventPhase::End,
        ),
        (
            VideoEventKind::Error(VideoPlaybackError::source("boom")),
            FfiVideoEventKind::ERROR,
            EventId::VIDEO_ERROR,
            EventPhase::Cancel,
        ),
        (
            VideoEventKind::SourceLoading,
            FfiVideoEventKind::SOURCE_LOADING,
            EventId::VIDEO_SOURCE_LOADING,
            EventPhase::Start,
        ),
        (
            VideoEventKind::SourceReplaced,
            FfiVideoEventKind::SOURCE_REPLACED,
            EventId::VIDEO_SOURCE_REPLACED,
            EventPhase::End,
        ),
        (
            VideoEventKind::Ready,
            FfiVideoEventKind::READY,
            EventId::VIDEO_READY,
            EventPhase::Start,
        ),
        (
            VideoEventKind::Paused,
            FfiVideoEventKind::PAUSED,
            EventId::VIDEO_PAUSED,
            EventPhase::Start,
        ),
        (
            VideoEventKind::Stopped,
            FfiVideoEventKind::STOPPED,
            EventId::VIDEO_STOPPED,
            EventPhase::End,
        ),
        (
            VideoEventKind::SeekCompleted,
            FfiVideoEventKind::SEEK_COMPLETED,
            EventId::VIDEO_SEEK_COMPLETED,
            EventPhase::End,
        ),
        (
            VideoEventKind::Stalled,
            FfiVideoEventKind::STALLED,
            EventId::VIDEO_STALLED,
            EventPhase::Update,
        ),
    ] {
        assert_eq!(
            FfiVideoEventKind(acacia_video::engine::video_event_kind_code(&kind)),
            generated,
            "{kind:?} disagrees with schema"
        );
        assert_eq!(video_event_spec(&kind), (expected_id, expected_phase));
    }
}

#[test]
fn the_generated_backends_match_the_engine_codes() {
    assert_eq!(
        FfiVideoBackend(BackendId::Av1Software.code()),
        FfiVideoBackend::AV1_SOFTWARE
    );
    assert_eq!(FfiVideoBackend(BackendId::Vulkan.code()), FfiVideoBackend::VULKAN);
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

#[test]
fn an_authored_id_resolves_to_the_token_its_events_carry() {
    let entity = Entity::new(7, 1);
    assert_eq!(
        token_for(entity, "intro"),
        VideoSurfaceId::authored(entity, "intro").token().value()
    );
    assert_ne!(token_for(entity, "intro"), token_for(entity, "outro"));
    assert_ne!(token_for(entity, "intro"), token_for(Entity::new(8, 1), "intro"));
}

#[test]
fn a_token_cannot_be_asked_for_without_an_id() {
    let entity = FfiEntity::from(Entity::new(7, 1)).0;
    // SAFETY: null pointer with positive length is rejected before dereference.
    assert_eq!(unsafe { acacia_video_surface_token(entity, std::ptr::null(), 4) }, 0);
    // SAFETY: valid 1-byte buffer with zero length is rejected safely.
    assert_eq!(unsafe { acacia_video_surface_token(entity, b"x".as_ptr(), 0) }, 0);
    // SAFETY: valid 1-byte buffer with negative length is rejected safely.
    assert_eq!(unsafe { acacia_video_surface_token(entity, b"x".as_ptr(), -1) }, 0);
    // SAFETY: points to valid 2-byte stack array within declared byte length.
    let invalid_utf8 = unsafe { acacia_video_surface_token(entity, [0xFFu8, 0xFE].as_ptr(), 2) };
    assert_eq!(invalid_utf8, 0);
    assert_eq!(VideoSurfaceToken::NONE.value(), 0);
}
