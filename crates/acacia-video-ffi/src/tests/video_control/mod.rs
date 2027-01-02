use super::*;
use acacia_core::engine::EntityBits;
use acacia_core::{AssetId, AssetRef, Entity};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_loader::Handle;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_video::engine::{video_budget, video_fail, video_observe, video_open, video_source_request};
use acacia_video::{
    BackendId, PlaybackSession, SourceRequest, VideoError, VideoErrorCategory, VideoPlaybackState, VideoReadiness,
    VideoSurfaceId,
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
        has_error: 0,
        audio_muted: 0,
        audio_enabled: 0,
        audio_priority: 0,
        audio_volume: 0.0,
        audio_bus: 0,
        abi_version: 0,
        audio_underrun_frames: 0,
    }
}

fn world_with_surface() -> (World, VideoSurfaceId) {
    let mut world = World::new();
    let entity = world.spawn();
    let id = VideoSurfaceId::authored(entity, "intro");
    let mut state = VideoState::default();
    let session = PlaybackSession::new(Handle::new(AssetId::new()), "clip.webm".into(), video_budget(&state));
    video_open(&mut state, id.clone(), session);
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
        let (status, snapshot) = read(id.surface().value());
        (snapshot, status)
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(snapshot.abi_version, VIDEO_ABI_VERSION);
    assert_eq!(snapshot.surface, id.surface().value());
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
    assert_eq!(snapshot.has_error, 0);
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
        acacia_video_read_snapshot(VIDEO_ABI_VERSION, id.surface().value(), Out::null())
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

    assert_eq!(none, StatusCode::InvalidHandle);
    assert_eq!(stale, StatusCode::InvalidHandle);
}

/// The text cannot ride inside a fixed-layout record, so it is fetched
/// separately -- and a surface with no failure must not leave an earlier one's
/// message reachable.
#[test]
fn a_failure_travels_as_a_category_here_and_a_message_alongside() {
    let (mut world, id) = world_with_surface();
    let failed = VideoSurfaceId::authored(id.entity(), "outro");
    video_fail(
        &mut world.get_resource_mut::<VideoState>().unwrap(),
        &failed,
        VideoPlaybackError::source("no such file"),
    );
    let status = enter_world(&mut world, |_| {
        let (status, snapshot) = read(failed.surface().value());
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            snapshot.readiness.0,
            acacia_video::engine::video_readiness_code(VideoReadiness::Failed)
        );
        assert_eq!(snapshot.has_error, 1);
        assert_eq!(
            snapshot.error_category,
            FfiVideoErrorCategory(acacia_video::engine::video_error_category_code(
                VideoErrorCategory::Source
            ))
        );
        assert_eq!(read_message(), "no such file");

        let (status, _) = read(id.surface().value());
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
    video_fail(
        &mut world.get_resource_mut::<VideoState>().unwrap(),
        &failed,
        acacia_video::engine::video_playback_error_decode(
            &VideoError::Decode("bad packet".into()),
            Some(BackendId::Av1Software),
        ),
    );
    let snapshot = enter_world(&mut world, |_| {
        let (_, snapshot) = read(failed.surface().value());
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
        assert_eq!(acacia_video_play(id.surface().value()), StatusCode::Ok);
        assert_eq!(acacia_video_set_looping(id.surface().value(), 1), StatusCode::Ok);
        assert_eq!(acacia_video_set_speed(id.surface().value(), 2.0), StatusCode::Ok);
        let (_, playing) = read(id.surface().value());

        assert_eq!(acacia_video_pause(id.surface().value()), StatusCode::Ok);
        let (_, paused) = read(id.surface().value());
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
        let (_, before) = read(id.surface().value());
        assert_eq!(before.audio_volume, 1.0);
        assert_eq!(before.audio_muted, 0);
        assert_eq!(before.audio_enabled, 1);
        assert_eq!(before.audio_bus, 0);
        assert_eq!(before.audio_priority, 200);

        let surface = id.surface().value();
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
    video_fail(
        &mut world.get_resource_mut::<VideoState>().unwrap(),
        &failed,
        VideoPlaybackError::source("no such file"),
    );
    let (snapshot, status) = enter_world(&mut world, |_| {
        let status = acacia_video_set_volume(failed.surface().value(), 0.5);
        let (_, snapshot) = read(failed.surface().value());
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

/// The element a script holds names the surface it presents, and the token
/// that comes back is the one every other export takes.
#[test]
fn an_element_names_the_surface_it_presents() {
    let (mut world, id) = world_with_surface();
    let element = Entity::new(5, 0);
    video_observe(&mut world.get_resource_mut::<VideoState>().unwrap(), &id, element);

    let (status, surface) = enter_world(&mut world, |_| {
        let mut surface = 0u64;
        let status = acacia_video_surface_of(FfiEntity::from(element), Out::from(&mut surface));
        (status, surface)
    })
    .expect("no world is bound");

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(surface, id.surface().value());
}

/// An element presenting no surface is refused and nothing is written, and a
/// missing output slot is refused before the state is read.
#[test]
fn an_element_presenting_no_surface_is_refused() {
    let (mut world, _) = world_with_surface();
    let last_error = acacia_scripting_core::error_buffer::peek_last_error;
    let element = FfiEntity::from(Entity::new(6, 0));

    let (status, surface) = enter_world(&mut world, |_| {
        let mut surface = 0u64;
        let status = acacia_video_surface_of(element, Out::from(&mut surface));
        (status, surface)
    })
    .expect("no world is bound");
    assert_eq!(status, StatusCode::InvalidHandle);
    assert_eq!(surface, 0);
    assert_eq!(last_error(), "no video surface is presented by this element");

    let null = enter_world(&mut world, |_| acacia_video_surface_of(element, Out::null())).expect("no world is bound");
    assert_eq!(null, StatusCode::InvalidArgument);
    assert_eq!(last_error(), "out_surface: null pointer");
}

/// Without a world there is no state to ask, which is the host's failure
/// rather than the element's.
#[test]
fn an_element_is_not_resolved_without_a_world() {
    let mut surface = 0u64;
    let status = acacia_video_surface_of(FfiEntity::from(Entity::new(6, 0)), Out::from(&mut surface));

    assert_eq!(status, StatusCode::InternalError);
    assert_eq!(surface, 0);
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

    assert_eq!(none, StatusCode::InvalidHandle);
    assert_eq!(stale, StatusCode::InvalidHandle);
}

/// A source is a request the presenter honours, so what this asserts is that
/// the request was recorded -- there is no asset server in this world to open
/// it with.
#[test]
fn a_source_set_here_is_recorded_for_the_presenter() {
    let (mut world, id) = world_with_surface();
    let clip = AssetId::new();
    enter_world(&mut world, |scope| {
        let bytes = *clip.value().as_bytes();
        let status = acacia_video_set_source(id.surface().value(), Some(&bytes));
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                video_source_request(&world.get_resource::<VideoState>().unwrap(), &id),
                Some(&SourceRequest::Set(AssetRef::new(clip)))
            );
        });

        assert_eq!(acacia_video_clear_source(id.surface().value()), StatusCode::Ok);
    })
    .expect("no world is bound");
    assert_eq!(
        video_source_request(&world.get_resource::<VideoState>().unwrap(), &id),
        Some(&SourceRequest::Clear)
    );
}

/// No id and the nil id both name no clip, and are refused before the surface
/// is touched, each with a last error that says which.
#[test]
fn a_source_naming_no_clip_is_rejected_before_the_surface_is_touched() {
    let (mut world, id) = world_with_surface();
    let last_error = acacia_scripting_core::error_buffer::peek_last_error;
    enter_world(&mut world, |_| {
        let surface = id.surface().value();

        assert_eq!(acacia_video_set_source(surface, None), StatusCode::InvalidArgument);
        assert_eq!(last_error(), "asset_id_ptr: null pointer");

        let nil = [0u8; 16];
        assert_eq!(
            acacia_video_set_source(surface, Some(&nil)),
            StatusCode::InvalidArgument
        );
        assert_eq!(last_error(), "video source names no clip");
    })
    .expect("no world is bound");

    assert!(video_source_request(&world.get_resource::<VideoState>().unwrap(), &id).is_none());
}

/// A clip handed to a token naming no surface is refused like any other
/// command on it.
#[test]
fn a_source_for_a_token_naming_no_surface_is_rejected() {
    let (mut world, _) = world_with_surface();
    let bytes = *AssetId::new().value().as_bytes();
    let stale = enter_world(&mut world, |_| {
        acacia_video_set_source(0x1234_5678_9abc_def0, Some(&bytes))
    })
    .expect("no world is bound");

    assert_eq!(stale, StatusCode::InvalidHandle);
}

/// Two spellings of one contract are only worth having while they agree.
#[test]
fn the_generated_constants_match_the_engine_codes() {
    assert_eq!(
        FfiVideoReadiness::NO_SOURCE.0,
        acacia_video::engine::video_readiness_code(VideoReadiness::NoSource)
    );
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
}

/// A bad buffer is refused with the same status as before, and the last error
/// names the parameter it came in.
#[test]
fn bad_buffers_name_the_parameter() {
    let (mut world, _) = world_with_surface();
    enter_world(&mut world, |_| {
        let last_error = acacia_scripting_core::error_buffer::peek_last_error;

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
}
