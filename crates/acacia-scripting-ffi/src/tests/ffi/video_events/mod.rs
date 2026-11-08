use super::*;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_video::{
    BackendId, PlaybackError, VideoError, VideoErrorCategory, VideoSurfaceId, VideoSurfaceToken,
};

fn blank_event() -> FfiVideoEvent {
    FfiVideoEvent {
        entity: 0,
        surface: 0,
        event_type: FfiVideoEventType(0),
        error_category: FfiVideoErrorCategory(0),
        error_backend: FfiVideoBackend(0),
        error_retryable: 0,
        surface_stable: 0,
        generation: 0,
        abi_version: 0,
    }
}

fn world_with_event(kind: VideoEventKind) -> (World, acacia_core::Entity) {
    world_with_surface_event(VideoSurfaceId::authored, kind)
}

fn world_with_surface_event(
    surface: fn(acacia_core::Entity, &str) -> VideoSurfaceId,
    kind: VideoEventKind,
) -> (World, acacia_core::Entity) {
    let mut world = World::new();
    let entity = world.spawn();
    world.insert_resource(VideoState::new());
    world
        .get_resource_mut::<VideoState>()
        .unwrap()
        .events
        .push(acacia_video::VideoEvent {
            surface: surface(entity, "intro"),
            generation: 1,
            kind,
        });
    (world, entity)
}

fn token_for(entity: acacia_core::Entity, id: &str) -> u64 {
    // SAFETY: `id` is a `&str` borrowed for this call, so `id.as_ptr()` points to `id.len()`
    // readable bytes, which is the `id`/`id_len` pair `acacia_video_surface_token` requires; the
    // test ids are a few bytes long, so the `as i32` length is exact.
    unsafe { acacia_video_surface_token(FfiEntity::from(entity).0, id.as_ptr(), id.len() as i32) }
}

fn read_message(index: i32) -> String {
    // SAFETY: a null `buf` is the size query `acacia_video_event_message` documents, so nothing is
    // written and the zero `buf_len` is never used as a capacity.
    let required = unsafe { acacia_video_event_message(index, std::ptr::null_mut(), 0) };
    assert!(required > 0, "message size query failed");
    let mut buf = vec![0u8; required as usize];
    // SAFETY: `buf` is a `Vec` of exactly `required` bytes owned by this function and `required` is
    // passed as `buf_len`, so the export writes only inside the vector.
    let written = unsafe { acacia_video_event_message(index, buf.as_mut_ptr(), required) };
    assert_eq!(written, required);
    assert_eq!(buf[required as usize - 1], 0, "message is null terminated");
    String::from_utf8(buf[..required as usize - 1].to_vec()).expect("message is utf-8")
}

#[test]
fn read_drains_lifecycle_events() {
    let (mut world, entity) = world_with_event(VideoEventKind::Looped);
    enter_world(&mut world, |_| {
        let mut out = [blank_event()];
        let count =
            // SAFETY: `out` is a live one-element array on this closure's frame, aligned for
            // `FfiVideoEvent`, and `out.len()` (1) is passed as `out_capacity`; nothing else
            // borrows it during the call.
            unsafe { acacia_video_events_read(VIDEO_ABI_V1, out.as_mut_ptr(), out.len() as i32) };
        assert_eq!(count, 1);
        assert_eq!(out[0].entity, FfiEntity::from(entity).0);
        assert_eq!(out[0].abi_version, VIDEO_ABI_V1);
        assert_eq!(out[0].event_type, FfiVideoEventType::LOOPED);
        assert_eq!(
            out[0].surface,
            token_for(entity, "intro"),
            "the token an event carries is the one an authored id resolves to"
        );
        assert_eq!(out[0].surface_stable, 1);
        assert_eq!(
            // SAFETY: `out` is the same one-element array, still live and only borrowed here, with
            // its length 1 passed as the capacity; the queue is already drained, so nothing is
            // written.
            unsafe { acacia_video_events_read(VIDEO_ABI_V1, out.as_mut_ptr(), out.len() as i32) },
            0,
            "events are drained"
        );
    })
    .expect("no world is bound");
}

#[test]
fn abi_mismatch_is_rejected_before_touching_the_event_buffer() {
    let mut out = blank_event();
    out.entity = 0xABCD;
    out.abi_version = 99;
    let before = out;

    for (version, reason) in [
        (0, "predates first supported version"),
        (VIDEO_ABI_V1 + 1, "is newer than supported version"),
    ] {
        // SAFETY: `&mut out` is one live, aligned `FfiVideoEvent` on this frame and capacity 1 is
        // passed, which meets the contract; the unsupported `version` is refused by
        // `require_video_abi` before `out_events` is touched.
        let result = unsafe { acacia_video_events_read(version, &mut out, 1) };
        assert_eq!(result, -1);
        assert_eq!(
            out, before,
            "ABI rejection must not write the output record"
        );

        let error = acacia_scripting_core::error_buffer::peek_last_error();
        assert!(error.contains(&format!("version {version}")), "{error}");
        assert!(
            error.contains(&format!("version {VIDEO_ABI_V1}")),
            "{error}"
        );
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn a_lifecycle_event_carries_no_failure() {
    let (mut world, _) = world_with_event(VideoEventKind::Started);
    enter_world(&mut world, |_| {
        let mut out = [blank_event()];
        assert_eq!(
            // SAFETY: `out` is a one-element array local to this closure and its length 1 is passed
            // as `out_capacity`, so the one `Started` event is written into `out[0]` only.
            unsafe { acacia_video_events_read(VIDEO_ABI_V1, out.as_mut_ptr(), out.len() as i32) },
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
    })
    .expect("no world is bound");
}

#[test]
fn a_decode_failure_crosses_with_category_backend_and_message() {
    let error = VideoError::Decode("frame 4 rejected".to_owned());
    let (mut world, _) = world_with_event(VideoEventKind::Error(PlaybackError::decode(
        &error,
        Some(BackendId::Vulkan),
    )));
    enter_world(&mut world, |_| {
        let mut out = [blank_event()];
        assert_eq!(
            // SAFETY: `out` provides one writable, aligned `FfiVideoEvent` slot, exclusively
            // borrowed for this call, and the capacity passed is that single slot.
            unsafe { acacia_video_events_read(VIDEO_ABI_V1, out.as_mut_ptr(), out.len() as i32) },
            1
        );
        assert_eq!(out[0].event_type, FfiVideoEventType::ERROR);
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
    })
    .expect("no world is bound");
}

#[test]
fn a_load_failure_is_retryable_and_names_no_backend() {
    let (mut world, _) = world_with_event(VideoEventKind::Error(PlaybackError::source(
        "clip.webm not found",
    )));
    enter_world(&mut world, |_| {
        let mut out = [blank_event()];
        assert_eq!(
            // SAFETY: `out.as_mut_ptr()` and `out.len()` describe exactly the one-slot array
            // declared above, which outlives the call, so the load-failure event lands inside it.
            unsafe { acacia_video_events_read(VIDEO_ABI_V1, out.as_mut_ptr(), out.len() as i32) },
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
    })
    .expect("no world is bound");
}

#[test]
fn a_short_buffer_reports_the_size_it_needs_without_writing() {
    let (mut world, _) = world_with_event(VideoEventKind::Error(PlaybackError::source("too long")));
    enter_world(&mut world, |_| {
        let mut out = [blank_event()];
        assert_eq!(
            // SAFETY: `out` is the closure's one-element array and `out.len()` is passed as the
            // capacity, so the single drained event is the only write.
            unsafe { acacia_video_events_read(VIDEO_ABI_V1, out.as_mut_ptr(), out.len() as i32) },
            1
        );
        let mut buf = [0xABu8; 4];
        // SAFETY: `buf` is a live 4-byte array on this frame and `buf.len()` (4) is passed as
        // `buf_len`, so the export may write at most those bytes; the message needs 9, so it writes
        // none.
        let required = unsafe { acacia_video_event_message(0, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(required, "too long".len() as i32 + 1);
        assert_eq!(buf, [0xAB; 4], "nothing is written into a buffer too small");
    })
    .expect("no world is bound");
}

#[test]
fn a_message_index_outside_the_last_drain_is_rejected() {
    let (mut world, _) = world_with_event(VideoEventKind::Started);
    enter_world(&mut world, |_| {
        let mut out = [blank_event()];
        assert_eq!(
            // SAFETY: `out` is a live one-element array and its length 1 is the capacity, so
            // draining the one queued event writes only `out[0]`.
            unsafe { acacia_video_events_read(VIDEO_ABI_V1, out.as_mut_ptr(), out.len() as i32) },
            1
        );
        assert_eq!(
            // SAFETY: a null `buf` is the documented size-query case, so the export never writes;
            // index 1 lies outside the one-event drain and is refused.
            unsafe { acacia_video_event_message(1, std::ptr::null_mut(), 0) },
            -1
        );
        assert_eq!(
            // SAFETY: a null `buf` is the documented size query, so no memory is written while the
            // negative index is refused.
            unsafe { acacia_video_event_message(-1, std::ptr::null_mut(), 0) },
            -1
        );
    })
    .expect("no world is bound");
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
        FfiVideoErrorCategory(VideoErrorCategory::Presentation.code()),
        FfiVideoErrorCategory::PRESENTATION
    );
    assert_eq!(
        FfiVideoErrorCategory(VideoErrorCategory::Capacity.code()),
        FfiVideoErrorCategory::CAPACITY
    );
    assert_eq!(
        FfiVideoErrorCategory(0),
        FfiVideoErrorCategory::NONE,
        "zero must stay the not-a-failure value"
    );
}

/// Same reason as the categories above, and a sharper one: the schema lists the
/// kinds in ABI order while the engine declares them in lifecycle order, so
/// nothing but this test holds the two lists together.
#[test]
fn the_generated_event_types_match_the_engine_codes() {
    for (kind, generated) in [
        (VideoEventKind::Started, FfiVideoEventType::STARTED),
        (VideoEventKind::Ended, FfiVideoEventType::ENDED),
        (VideoEventKind::Looped, FfiVideoEventType::LOOPED),
        (
            VideoEventKind::Error(PlaybackError::source("boom")),
            FfiVideoEventType::ERROR,
        ),
        (
            VideoEventKind::SourceLoading,
            FfiVideoEventType::SOURCE_LOADING,
        ),
        (
            VideoEventKind::SourceReplaced,
            FfiVideoEventType::SOURCE_REPLACED,
        ),
        (VideoEventKind::Ready, FfiVideoEventType::READY),
        (VideoEventKind::Paused, FfiVideoEventType::PAUSED),
        (VideoEventKind::Stopped, FfiVideoEventType::STOPPED),
        (
            VideoEventKind::SeekCompleted,
            FfiVideoEventType::SEEK_COMPLETED,
        ),
        (VideoEventKind::Stalled, FfiVideoEventType::STALLED),
    ] {
        assert_eq!(
            FfiVideoEventType(kind.code()),
            generated,
            "{kind:?} disagrees with the schema"
        );
    }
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

/// The whole point of the token: a game holds an authored id, an event carries
/// a digest, and the two have to meet.
#[test]
fn an_authored_id_resolves_to_the_token_its_events_carry() {
    let entity = acacia_core::Entity::new(7, 1);
    assert_eq!(
        token_for(entity, "intro"),
        VideoSurfaceId::authored(entity, "intro").token().get()
    );
    assert_ne!(
        token_for(entity, "intro"),
        token_for(entity, "outro"),
        "two elements on one canvas are two surfaces"
    );
    assert_ne!(
        token_for(entity, "intro"),
        token_for(acacia_core::Entity::new(8, 1), "intro"),
        "the same id on another canvas is another surface"
    );
}

#[test]
fn a_token_cannot_be_asked_for_without_an_id() {
    let entity = FfiEntity::from(acacia_core::Entity::new(7, 1)).0;
    assert_eq!(
        // SAFETY: the contract allows a null `id` only with a zero length, so null with length 4 is
        // outside it; `utf8` calls `checked_len`, which returns `ArgError::Null` for a null pointer
        // with a nonzero length before any read.
        unsafe { acacia_video_surface_token(entity, std::ptr::null(), 4) },
        0
    );
    assert_eq!(
        // SAFETY: `b"x"` is a static one-byte literal, which covers the zero `id_len` passed;
        // `utf8` reads nothing for a zero length and the export refuses the empty id.
        unsafe { acacia_video_surface_token(entity, b"x".as_ptr(), 0) },
        0
    );
    assert_eq!(
        // SAFETY: a negative `id_len` is outside the contract, but `utf8` refuses it in
        // `Len::to_usize` (`ArgError::NegativeLength`) before `checked_len` looks at the pointer,
        // so the static `b"x"` is never read.
        unsafe { acacia_video_surface_token(entity, b"x".as_ptr(), -1) },
        0
    );
    assert_eq!(
        // SAFETY: the temporary `[0xFF, 0xFE]` array lives until this call returns, so its pointer
        // covers the 2 readable bytes passed as `id_len`; the export only reads them to reject the
        // invalid UTF-8 and keeps no reference.
        unsafe { acacia_video_surface_token(entity, [0xFFu8, 0xFE].as_ptr(), 2) },
        0,
        "an id that is not UTF-8 names nothing"
    );
    assert_eq!(
        VideoSurfaceToken::NONE.get(),
        0,
        "zero is the value that names no surface"
    );
}

/// An element with no authored id is keyed by where it sits, so its token is
/// real but says so.
#[test]
fn a_positional_surface_reports_that_its_token_will_move() {
    let (mut world, entity) = world_with_surface_event(
        |entity, _| VideoSurfaceId::positional(entity, 12),
        VideoEventKind::Started,
    );
    enter_world(&mut world, |_| {
        let mut out = [blank_event()];
        assert_eq!(
            // SAFETY: `out` is a live one-element array on this closure's frame and 1 is passed as
            // its capacity, so the positional `Started` event is written into `out[0]` only.
            unsafe { acacia_video_events_read(VIDEO_ABI_V1, out.as_mut_ptr(), out.len() as i32) },
            1
        );
        assert_ne!(out[0].surface, 0, "it is still a surface");
        assert_eq!(out[0].surface_stable, 0);
        assert_ne!(
            out[0].surface,
            token_for(entity, "12"),
            "a position must not collide with the id that spells it"
        );
    })
    .expect("no world is bound");
}

/// A bad buffer is refused with the same return as before, and the last error
/// names the parameter it came in.
#[test]
fn bad_buffers_name_the_parameter() {
    let last_error = acacia_scripting_core::error_buffer::peek_last_error;

    // SAFETY: the contract allows a null `out_events` only with a zero capacity, so null with
    // length 2 is outside it; `out_slice` calls `checked_len`, which returns `ArgError::Null`
    // before anything is written.
    let null = unsafe { acacia_video_events_read(VIDEO_ABI_V1, std::ptr::null_mut(), 2) };
    assert_eq!(null, -1);
    assert_eq!(last_error(), "out_events: null pointer with length 2");
    let mut out = [blank_event()];
    // SAFETY: `out` is a live one-element array, but a negative capacity is outside the contract;
    // `out_slice` refuses -1 in `Len::to_usize` before `out_events` is examined, so nothing is
    // written.
    let negative = unsafe { acacia_video_events_read(VIDEO_ABI_V1, out.as_mut_ptr(), -1) };
    assert_eq!(negative, -1);
    assert_eq!(last_error(), "out_events: negative length -1");
    let mut words = [0u64; 5];
    let misaligned = words
        .as_mut_ptr()
        .cast::<u8>()
        .wrapping_add(1)
        .cast::<FfiVideoEvent>();
    assert_eq!(
        // SAFETY: `misaligned` is one byte into the 40-byte `words` array, so the 32 bytes after it
        // are in bounds but not aligned for `FfiVideoEvent`, and the contract's "writable events"
        // implies alignment; `checked_len` rejects it with `ArgError::Misaligned` before any write.
        unsafe { acacia_video_events_read(VIDEO_ABI_V1, misaligned, 1) },
        -1
    );
    assert_eq!(
        last_error(),
        "out_events: misaligned pointer for alignment 8"
    );
    assert_eq!(words, [0; 5], "a refused buffer is not written");

    let (mut world, _) = world_with_event(VideoEventKind::Error(PlaybackError::source("bad")));
    enter_world(&mut world, |_| {
        assert_eq!(
            // SAFETY: `out` is the one-element array declared above, still live and borrowed
            // nowhere else, and its length 1 is passed as `out_capacity`.
            unsafe { acacia_video_events_read(VIDEO_ABI_V1, out.as_mut_ptr(), out.len() as i32) },
            1
        );
    })
    .expect("no world is bound");
    let mut buf = [0xABu8; 8];
    // SAFETY: `buf` is a live 8-byte array, but a negative `buf_len` is outside the contract;
    // `query_out_slice` refuses -1 in `Len::to_usize` before looking at `buf`, so nothing is
    // written.
    let required = unsafe { acacia_video_event_message(0, buf.as_mut_ptr(), -1) };
    assert_eq!(
        required,
        "bad".len() as i32 + 1,
        "a negative length still answers the size"
    );
    assert_eq!(last_error(), "buf: negative length -1");
    assert_eq!(buf, [0xAB; 8]);

    let entity = FfiEntity::from(acacia_core::Entity::new(7, 1)).0;
    assert_eq!(
        // SAFETY: null `id` with length 4 is outside the contract, which allows null only with a
        // zero length; `checked_len` inside `utf8` returns `ArgError::Null` before any read.
        unsafe { acacia_video_surface_token(entity, std::ptr::null(), 4) },
        0
    );
    assert_eq!(last_error(), "id: null pointer with length 4");
    assert_eq!(
        // SAFETY: `b"x"` is a static literal, and the negative `id_len`, outside the contract, is
        // refused by `Len::to_usize` inside `utf8` before the pointer is examined.
        unsafe { acacia_video_surface_token(entity, b"x".as_ptr(), -1) },
        0
    );
    assert_eq!(last_error(), "id: negative length -1");
    assert_eq!(
        // SAFETY: the temporary `[0xFF]` array lives until this call returns and covers the one
        // byte passed as `id_len`; the export reads it only to report the invalid UTF-8.
        unsafe { acacia_video_surface_token(entity, [0xFFu8].as_ptr(), 1) },
        0
    );
    assert_eq!(last_error(), "id: invalid UTF-8 at byte 0");
    assert_eq!(
        // SAFETY: null with a zero length is the case the contract allows; `utf8` returns the empty
        // string without reading, and the export then refuses the empty id.
        unsafe { acacia_video_surface_token(entity, std::ptr::null(), 0) },
        0
    );
    assert_eq!(last_error(), "video surface id is empty");
}
