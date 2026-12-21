use super::*;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_video::{
    BackendId, PlaybackSession, SourceRequest, VideoError, VideoErrorCategory, VideoFit, VideoPlaybackState,
    VideoReadiness, VideoSurfaceId,
};

fn blank_snapshot() -> FfiVideoSnapshot {
    FfiVideoSnapshot {
        surface: 0,
        position: 0.0,
        duration: 0.0,
        speed: 0.0,
        width: 0,
        height: 0,
        generation: 0,
        readiness: FfiVideoReadiness(0),
        state: FfiVideoPlaybackState(0),
        looping: 0,
        has_audio: 0,
        surface_stable: 0,
        backend: FfiVideoBackend(0),
        error_category: FfiVideoErrorCategory(0),
        error_backend: FfiVideoBackend(0),
        error_retryable: 0,
        audio_muted: 0,
        audio_enabled: 0,
        audio_priority: 0,
        audio_volume: 0.0,
        audio_bus: 0,
        fit: FfiVideoFit(0),
        align_x: 0.0,
        align_y: 0.0,
        poster_when_stopped: 0,
        abi_version: 0,
        audio_underrun_frames: 0,
    }
}

fn world_with_surface() -> (World, VideoSurfaceId) {
    let mut world = World::new();
    let entity = world.spawn();
    let id = VideoSurfaceId::authored(entity, "intro");
    let mut state = VideoState::new();
    state.open(
        id.clone(),
        PlaybackSession::new(Handle::new(AssetId::new()), "clip.webm".into(), state.budget()),
    );
    world.insert_resource(state);
    (world, id)
}

fn read(surface: u64) -> (StatusCode, FfiVideoSnapshot) {
    let mut snapshot = blank_snapshot();
    let status = acacia_video_read_snapshot(VIDEO_ABI_VERSION, surface, Out::from(&mut snapshot));
    (status, snapshot)
}

fn read_message() -> String {
    // SAFETY: a null `buf` is the size query `acacia_video_snapshot_message` documents, so the
    // export writes nothing and only returns the required size.
    let required = unsafe { acacia_video_snapshot_message(std::ptr::null_mut(), 0) };
    assert!(required > 0, "message size query failed");
    let mut buf = vec![0u8; required as usize];
    // SAFETY: `buf` is a `Vec` of exactly `required` bytes owned by this function and `required` is
    // passed as `buf_len`, so the export's write stays inside the vector.
    let written = unsafe { acacia_video_snapshot_message(buf.as_mut_ptr(), required) };
    assert_eq!(written, required);
    assert_eq!(buf[required as usize - 1], 0, "message is null terminated");
    String::from_utf8(buf[..required as usize - 1].to_vec()).expect("message is utf-8")
}

/// The whole point of the snapshot: one call, one moment.
#[test]
fn a_snapshot_reports_the_surface_it_names() {
    let (mut world, id) = world_with_surface();
    let (snapshot, status) = enter_world(&mut world, |_| {
        let (status, snapshot) = read(id.token().value());
        (snapshot, status)
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(snapshot.abi_version, VIDEO_ABI_VERSION);
    assert_eq!(snapshot.surface, id.token().value());
    assert_eq!(snapshot.surface_stable, 1);
    assert_eq!(snapshot.generation, 1);
    assert_eq!(
        snapshot.state.0,
        acacia_video::engine::video_playback_state_code(VideoPlaybackState::Stopped)
    );
    assert_eq!(
        snapshot.readiness.0,
        acacia_video::engine::video_readiness_code(VideoReadiness::Loading)
    );
    assert_eq!(snapshot.error_category, FfiVideoErrorCategory(0));
    assert_eq!(snapshot.audio_underrun_frames, 0);
}

#[test]
fn abi_mismatch_is_rejected_before_touching_the_snapshot() {
    let unsupported = VIDEO_ABI_VERSION + 1;
    let mut before = blank_snapshot();
    before.surface = 0xABCD;
    before.abi_version = unsupported;
    let mut snapshot = before;

    let status = acacia_video_read_snapshot(unsupported, 1, Out::from(&mut snapshot));
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(snapshot, before, "ABI rejection must not write the output record");
    assert_eq!(
        acacia_scripting_core::error_buffer::peek_last_error(),
        format!("video managed ABI: unsupported version {unsupported}; expected {VIDEO_ABI_VERSION}")
    );
}

/// A missing output record is an argument error named after the parameter.
#[test]
fn a_null_snapshot_output_names_the_argument() {
    let (mut world, id) = world_with_surface();
    let status = enter_world(&mut world, |_| {
        acacia_video_read_snapshot(VIDEO_ABI_VERSION, id.token().value(), Out::null())
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(
        acacia_scripting_core::error_buffer::peek_last_error(),
        "out_snapshot: null pointer"
    );
    assert_eq!(read_message(), "", "a rejected read parks no message");
}

#[test]
fn a_token_naming_no_surface_is_rejected_rather_than_answered() {
    let (mut world, _) = world_with_surface();
    let (none, stale) = enter_world(&mut world, |_| {
        let (none, _) = read(0);
        let (stale, _) = read(0x1234_5678_9abc_def0);
        (none, stale)
    })
    .expect("no world is bound");

    assert_eq!(none, StatusCode::InvalidArgument);
    assert_eq!(stale, StatusCode::InvalidHandle);
}

/// The text cannot ride inside a fixed-layout record, so it is fetched
/// separately -- and a surface with no failure must not leave an earlier one's
/// message reachable.
#[test]
fn a_failure_travels_as_a_category_here_and_a_message_alongside() {
    let (mut world, id) = world_with_surface();
    let failed = VideoSurfaceId::authored(id.entity(), "outro");
    world
        .get_resource_mut::<VideoState>()
        .unwrap()
        .fail(&failed, VideoPlaybackError::source("no such file"));
    let status = enter_world(&mut world, |_| {
        let (status, snapshot) = read(failed.token().value());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            snapshot.readiness.0,
            acacia_video::engine::video_readiness_code(VideoReadiness::Failed)
        );
        assert_eq!(
            snapshot.error_category,
            FfiVideoErrorCategory(acacia_video::engine::video_error_category_code(
                VideoErrorCategory::Source
            ))
        );
        assert_eq!(read_message(), "no such file");

        let (status, _) = read(id.token().value());
        status
    })
    .expect("no world is bound");
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(read_message(), "", "a good surface parks no message");
}

/// The backend a session chose is a different question from the backend a
/// failure came from, so both are carried.
#[test]
fn the_deciding_backend_and_the_failing_one_are_separate_fields() {
    let (mut world, id) = world_with_surface();
    let failed = VideoSurfaceId::authored(id.entity(), "outro");
    world.get_resource_mut::<VideoState>().unwrap().fail(
        &failed,
        acacia_video::engine::video_playback_error_decode(
            &VideoError::Decode("bad packet".into()),
            Some(BackendId::Av1Software),
        ),
    );
    let snapshot = enter_world(&mut world, |_| {
        let (_, snapshot) = read(failed.token().value());
        snapshot
    })
    .expect("no world is bound");

    assert_eq!(snapshot.error_backend, FfiVideoBackend(BackendId::Av1Software.code()));
    assert_eq!(
        snapshot.backend,
        FfiVideoBackend(0),
        "a surface with no session chose nothing"
    );
}

#[test]
fn the_transport_commands_reach_the_session() {
    let (mut world, id) = world_with_surface();
    let (paused, playing) = enter_world(&mut world, |_| {
        assert_eq!(acacia_video_play(id.token().value()), StatusCode::Ok);
        assert_eq!(acacia_video_set_looping(id.token().value(), 1), StatusCode::Ok);
        assert_eq!(acacia_video_set_speed(id.token().value(), 2.0), StatusCode::Ok);
        let (_, playing) = read(id.token().value());

        assert_eq!(acacia_video_pause(id.token().value()), StatusCode::Ok);
        let (_, paused) = read(id.token().value());
        (paused, playing)
    })
    .expect("no world is bound");

    assert_eq!(
        playing.state.0,
        acacia_video::engine::video_playback_state_code(VideoPlaybackState::Playing)
    );
    assert_eq!(playing.looping, 1);
    assert_eq!(playing.speed, 2.0);
    assert_eq!(
        paused.state.0,
        acacia_video::engine::video_playback_state_code(VideoPlaybackState::Paused)
    );
}

/// The defaults a surface reports are what the routing hardcoded before these
/// were settable, so a game that reads them and writes them back changes
/// nothing.
#[test]
fn the_audio_settings_cross_the_abi_and_read_back() {
    let (mut world, id) = world_with_surface();
    let after = enter_world(&mut world, |_| {
        let (_, before) = read(id.token().value());
        assert_eq!(before.audio_volume, 1.0);
        assert_eq!(before.audio_muted, 0);
        assert_eq!(before.audio_enabled, 1);
        assert_eq!(before.audio_bus, 0);
        assert_eq!(before.audio_priority, 200);

        let surface = id.token().value();
        assert_eq!(acacia_video_set_volume(surface, 0.25), StatusCode::Ok);
        assert_eq!(acacia_video_set_muted(surface, 1), StatusCode::Ok);
        assert_eq!(acacia_video_set_audio_enabled(surface, 0), StatusCode::Ok);
        assert_eq!(acacia_video_set_audio_bus(surface, 3), StatusCode::Ok);
        assert_eq!(acacia_video_set_audio_priority(surface, 10), StatusCode::Ok);

        let (_, after) = read(surface);
        after
    })
    .expect("no world is bound");

    assert_eq!(after.audio_volume, 0.25);
    assert_eq!(after.audio_muted, 1);
    assert_eq!(after.audio_enabled, 0);
    assert_eq!(after.audio_bus, 3);
    assert_eq!(after.audio_priority, 10);
}

/// They belong to the surface rather than to the clip on it, so unlike the
/// transport they are meaningful on one that failed to load a source.
#[test]
fn the_audio_settings_apply_to_a_surface_with_no_session() {
    let (mut world, id) = world_with_surface();
    let failed = VideoSurfaceId::authored(id.entity(), "outro");
    world
        .get_resource_mut::<VideoState>()
        .unwrap()
        .fail(&failed, VideoPlaybackError::source("no such file"));
    let (snapshot, status) = enter_world(&mut world, |_| {
        let status = acacia_video_set_volume(failed.token().value(), 0.5);
        let (_, snapshot) = read(failed.token().value());
        (snapshot, status)
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(snapshot.audio_volume, 0.5);
    assert_eq!(
        snapshot.readiness.0,
        acacia_video::engine::video_readiness_code(VideoReadiness::Failed)
    );
}

/// The presentation belongs to the surface the way the audio settings do, so
/// it too answers on one whose source never loaded.
#[test]
fn the_presentation_crosses_the_abi_and_reads_back() {
    let (mut world, id) = world_with_surface();
    let after = enter_world(&mut world, |_| {
        let surface = id.token().value();

        let (_, before) = read(surface);
        assert_eq!(before.fit.0, acacia_video::engine::video_fit_code(VideoFit::Contain));
        assert_eq!(before.align_x, 0.5);
        assert_eq!(before.align_y, 0.5);

        assert_eq!(
            acacia_video_set_fit(surface, acacia_video::engine::video_fit_code(VideoFit::Cover)),
            StatusCode::Ok
        );
        assert_eq!(acacia_video_set_alignment(surface, 0.0, 1.0), StatusCode::Ok);

        let (_, after) = read(surface);
        after
    })
    .expect("no world is bound");

    assert_eq!(after.fit.0, acacia_video::engine::video_fit_code(VideoFit::Cover));
    assert_eq!(after.align_x, 0.0);
    assert_eq!(after.align_y, 1.0);
}

/// A code from a newer build names a fit this one cannot honour, and guessing
/// at it would leave the surface presenting something nobody asked for.
#[test]
fn a_fit_code_this_build_does_not_know_is_rejected() {
    let (mut world, id) = world_with_surface();
    let (snapshot, status) = enter_world(&mut world, |_| {
        let status = acacia_video_set_fit(id.token().value(), 9);
        let (_, snapshot) = read(id.token().value());
        (snapshot, status)
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(snapshot.fit.0, acacia_video::engine::video_fit_code(VideoFit::Contain));
}

#[test]
fn a_command_on_a_token_naming_no_surface_is_rejected() {
    let (mut world, _) = world_with_surface();
    let (none, stale) = enter_world(&mut world, |_| {
        let none = acacia_video_play(0);
        let stale = acacia_video_stop(0x1234_5678_9abc_def0);
        (none, stale)
    })
    .expect("no world is bound");

    assert_eq!(none, StatusCode::InvalidArgument);
    assert_eq!(stale, StatusCode::InvalidHandle);
}

/// A source is a request the presenter honours, so what this asserts is that
/// the request was recorded -- there is no asset server in this world to open
/// it with.
#[test]
fn a_source_set_here_is_recorded_for_the_presenter() {
    let (mut world, id) = world_with_surface();
    enter_world(&mut world, |scope| {
        let src = "other.webm";
        let status =
            // SAFETY: `src` is a `&'static str`, so `src.as_ptr()` points to the `src.len()`
            // readable bytes passed as `src_len`, as `acacia_video_set_source` requires.
            unsafe { acacia_video_set_source(id.token().value(), src.as_ptr(), src.len() as i32) };
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_resource::<VideoState>().unwrap().source_request(&id),
                Some(&SourceRequest::Set(src.into()))
            );
        });

        assert_eq!(acacia_video_clear_source(id.token().value()), StatusCode::Ok);
    })
    .expect("no world is bound");
    assert_eq!(
        world.get_resource::<VideoState>().unwrap().source_request(&id),
        Some(&SourceRequest::Clear)
    );
}

#[test]
fn an_empty_or_invalid_source_is_rejected_before_the_surface_is_touched() {
    let (mut world, id) = world_with_surface();
    let (empty, negative, not_utf8) = enter_world(&mut world, |_| {
        // SAFETY: null with a zero `src_len` is the case the contract allows; `utf8` yields the
        // empty string without reading and the export refuses it.
        let empty = unsafe { acacia_video_set_source(id.token().value(), std::ptr::null(), 0) };
        // SAFETY: `b"x"` is a static literal, but a negative `src_len` is outside the contract;
        // `utf8` refuses it in `Len::to_usize` (`ArgError::NegativeLength`) before the pointer is
        // checked or read.
        let negative = unsafe { acacia_video_set_source(id.token().value(), b"x".as_ptr(), -1) };
        // SAFETY: the temporary `[0xff]` array lives until this call returns, so its pointer covers
        // the one readable byte passed as `src_len`; the export reads it only to reject the invalid
        // UTF-8.
        let not_utf8 = unsafe { acacia_video_set_source(id.token().value(), [0xffu8].as_ptr(), 1) };
        (empty, negative, not_utf8)
    })
    .expect("no world is bound");

    assert_eq!(empty, StatusCode::InvalidArgument);
    assert_eq!(negative, StatusCode::InvalidArgument);
    assert_eq!(not_utf8, StatusCode::InvalidArgument);
    assert!(
        world
            .get_resource::<VideoState>()
            .unwrap()
            .source_request(&id)
            .is_none()
    );
}

/// Two spellings of one contract are only worth having while they agree.
#[test]
fn the_generated_constants_match_the_engine_codes() {
    assert_eq!(
        FfiVideoReadiness::LOADING.0,
        acacia_video::engine::video_readiness_code(VideoReadiness::Loading)
    );
    assert_eq!(
        FfiVideoReadiness::READY.0,
        acacia_video::engine::video_readiness_code(VideoReadiness::Ready)
    );
    assert_eq!(
        FfiVideoReadiness::FAILED.0,
        acacia_video::engine::video_readiness_code(VideoReadiness::Failed)
    );
    assert_eq!(
        FfiVideoPlaybackState::STOPPED.0,
        acacia_video::engine::video_playback_state_code(VideoPlaybackState::Stopped)
    );
    assert_eq!(
        FfiVideoPlaybackState::PLAYING.0,
        acacia_video::engine::video_playback_state_code(VideoPlaybackState::Playing)
    );
    assert_eq!(
        FfiVideoPlaybackState::PAUSED.0,
        acacia_video::engine::video_playback_state_code(VideoPlaybackState::Paused)
    );
    assert_eq!(
        FfiVideoFit::CONTAIN.0,
        acacia_video::engine::video_fit_code(VideoFit::Contain)
    );
    assert_eq!(
        FfiVideoFit::COVER.0,
        acacia_video::engine::video_fit_code(VideoFit::Cover)
    );
    assert_eq!(
        FfiVideoFit::STRETCH.0,
        acacia_video::engine::video_fit_code(VideoFit::Stretch)
    );
    assert_eq!(
        FfiVideoFit::NATIVE.0,
        acacia_video::engine::video_fit_code(VideoFit::Native)
    );
}

/// The stills are strings, so they travel as a pointer and a length and are read
/// back from the engine rather than off the snapshot. The flag beside them fits
/// the record and does travel on it.
#[test]
fn the_stills_cross_the_abi_and_the_flag_reads_back() {
    let (mut world, id) = world_with_surface();
    let (after, error, poster) = enter_world(&mut world, |_| {
        let surface = id.token().value();

        let poster = "project://ui/loading.png";
        let error = "project://ui/broken.png";
        assert_eq!(
            // SAFETY: `poster` is a `&'static str`, so its pointer covers the `poster.len()`
            // readable bytes passed as `path_len`, and the export copies the path out.
            unsafe { acacia_video_set_poster(surface, poster.as_ptr(), poster.len() as i32) },
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: `error` is a `&'static str` whose pointer covers the `error.len()` readable
            // bytes passed as `path_len`.
            unsafe { acacia_video_set_error_poster(surface, error.as_ptr(), error.len() as i32) },
            StatusCode::Ok
        );
        assert_eq!(acacia_video_set_poster_when_stopped(surface, 1), StatusCode::Ok);

        let (_, after) = read(surface);
        (after, error, poster)
    })
    .expect("no world is bound");

    assert_eq!(after.poster_when_stopped, 1);
    let state = world.get_resource::<VideoState>().unwrap();
    assert_eq!(state.poster(&id), Some(poster));
    assert_eq!(state.error_poster(&id), Some(error));
}

/// Taking a still away is naming no path rather than a second call, so a null
/// pointer and an empty one both mean none -- and a caller with nothing to point
/// at need not invent a pointer to point with.
#[test]
fn a_path_naming_no_still_takes_the_poster_away() {
    let (mut world, id) = world_with_surface();
    let (cleared, empty, negative) = enter_world(&mut world, |_| {
        let surface = id.token().value();

        let poster = "project://ui/loading.png";
        assert_eq!(
            // SAFETY: `poster` is a static string, so `poster.as_ptr()` points to `poster.len()`
            // readable bytes, as `acacia_video_set_poster` requires.
            unsafe { acacia_video_set_poster(surface, poster.as_ptr(), poster.len() as i32) },
            StatusCode::Ok
        );
        // SAFETY: a null `path` is the documented no-still case and comes with a zero length, so
        // `utf8` reads nothing and the poster is cleared.
        let cleared = unsafe { acacia_video_set_poster(surface, std::ptr::null(), 0) };
        // SAFETY: `b"x"` is a static one-byte literal, which covers the zero `path_len` passed;
        // `utf8` reads nothing and the empty path clears the error poster.
        let empty = unsafe { acacia_video_set_error_poster(surface, b"x".as_ptr(), 0) };
        // SAFETY: a negative `path_len` is outside the contract, but `utf8` refuses it in
        // `Len::to_usize` before touching the static `b"x"`, and `poster_path` reports that as
        // `InvalidArgument`.
        let negative = unsafe { acacia_video_set_poster(surface, b"x".as_ptr(), -1) };
        (cleared, empty, negative)
    })
    .expect("no world is bound");

    assert_eq!(cleared, StatusCode::Ok);
    assert_eq!(empty, StatusCode::Ok);
    assert_eq!(
        negative,
        StatusCode::InvalidArgument,
        "a length nobody could have meant is refused rather than read"
    );
    let state = world.get_resource::<VideoState>().unwrap();
    assert_eq!(state.poster(&id), None);
    assert_eq!(state.error_poster(&id), None);
}

/// A bad buffer is refused with the same status as before, and the last error
/// names the parameter it came in.
#[test]
fn bad_buffers_name_the_parameter() {
    let (mut world, id) = world_with_surface();
    enter_world(&mut world, |_| {
        let surface = id.token().value();
        let last_error = acacia_scripting_core::error_buffer::peek_last_error;

        // SAFETY: each buffer is valid for its length, or is one the export must refuse unread.
        let null = unsafe { acacia_video_set_source(surface, std::ptr::null(), 3) };
        assert_eq!(null, StatusCode::InvalidArgument);
        assert_eq!(last_error(), "src: null pointer with length 3");
        // SAFETY: each buffer is valid for its length, or is one the export must refuse unread.
        let negative = unsafe { acacia_video_set_source(surface, b"x".as_ptr(), -1) };
        assert_eq!(negative, StatusCode::InvalidArgument);
        assert_eq!(last_error(), "src: negative length -1");
        // SAFETY: each buffer is valid for its length, or is one the export must refuse unread.
        let not_utf8 = unsafe { acacia_video_set_source(surface, [0xffu8].as_ptr(), 1) };
        assert_eq!(not_utf8, StatusCode::InvalidArgument);
        assert_eq!(last_error(), "src: invalid UTF-8 at byte 0");
        // SAFETY: each buffer is valid for its length, or is one the export must refuse unread.
        let empty = unsafe { acacia_video_set_source(surface, std::ptr::null(), 0) };
        assert_eq!(empty, StatusCode::InvalidArgument);
        assert_eq!(last_error(), "video source is empty");

        // SAFETY: each buffer is valid for its length, or is one the export must refuse unread.
        let negative = unsafe { acacia_video_set_poster(surface, b"x".as_ptr(), -1) };
        assert_eq!(negative, StatusCode::InvalidArgument);
        assert_eq!(last_error(), "path: negative length -1");
        // SAFETY: each buffer is valid for its length, or is one the export must refuse unread.
        let not_utf8 = unsafe { acacia_video_set_error_poster(surface, [0xffu8].as_ptr(), 1) };
        assert_eq!(not_utf8, StatusCode::InvalidArgument);
        assert_eq!(last_error(), "path: invalid UTF-8 at byte 0");
        // SAFETY: each buffer is valid for its length, or is one the export must refuse unread.
        let null = unsafe { acacia_video_set_poster(surface, std::ptr::null(), 4) };
        assert_eq!(null, StatusCode::Ok, "a null path names no still whatever its length");

        // SAFETY: each buffer is valid for its length, or is one the export must refuse unread.
        let expected = unsafe { acacia_video_snapshot_message(std::ptr::null_mut(), 0) };
        let mut buf = [0xABu8; 4];
        // SAFETY: each buffer is valid for its length, or is one the export must refuse unread.
        let required = unsafe { acacia_video_snapshot_message(buf.as_mut_ptr(), -1) };
        assert_eq!(required, expected, "a negative length still answers the size");
        assert_eq!(last_error(), "buf: negative length -1");
        assert_eq!(buf, [0xAB; 4]);
    })
    .expect("no world is bound");
    assert_eq!(world.get_resource::<VideoState>().unwrap().poster(&id), None);
}
