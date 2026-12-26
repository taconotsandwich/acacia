// Transport driven from the document, and the rule that keeps the document from
// being the only thing that can drive it. Included rather than a module of its
// own, following `audio_sync.rs`: the helpers these tests share live in the
// parent file.

#[test]
fn seek_repositions_stream_and_publishes_status() {
    let video = write_temp_video("seek");
    let markup = format!(
        "<div><Video src=\"{}\" autoplay=\"true\"/></div>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.presented().is_some())
    });

    let duration = world
        .resource::<VideoState>()
        .sessions
        .values()
        .next()
        .expect("session")
        .duration();
    let target = duration * 0.5;
    control(&mut world, entity, |surface| surface.seek(target));

    // The frame has to *cover* the target rather than merely precede it: the
    // picture from before a seek is held while the seek decodes, and it
    // precedes every target ahead of it, so the weaker test would pass on it.
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .and_then(|session| session.presented())
            .is_some_and(|presented| {
                presented.frame.pts <= target + 1e-6
                    && presented.frame.pts + presented.frame.duration > target
            })
    });

    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert!((session.position() - target).abs() < 1e-6);
    let presented = session.presented().expect("frame after seek");
    assert!(presented.frame.pts <= target + 1e-6);
    assert!(presented.frame.pts + presented.frame.duration > target);

    let token = state.surface_ids().next().expect("surface").token();
    let snapshot = state.snapshot(token).expect("snapshot");
    assert!((snapshot.position - target).abs() < 1e-6);
    assert_eq!(snapshot.duration, duration);

    std::fs::remove_file(video).ok();
}

#[test]
fn playing_again_after_end_restarts_from_zero() {
    let video = write_temp_video("restart-ended");
    let markup = format!(
        "<div><Video src=\"{}\" autoplay=\"true\"/></div>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    world
        .resource_mut::<VideoState>()
        .sessions
        .values_mut()
        .next()
        .expect("session")
        .park_ended();
    control(&mut world, entity, |surface| surface.play());

    acacia_ui_mount::ui_extension_system(&mut world);
    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert_eq!(session.state(), VideoPlaybackState::Playing);
    assert_eq!(session.position(), 0.0);

    std::fs::remove_file(video).ok();
}

/// The transport API cannot be a contract while markup overwrites it every
/// frame, so markup is applied when it changes and not otherwise.
#[test]
fn unchanged_markup_does_not_undo_the_transport_api() {
    let video = write_temp_video("api-owns-transport");
    let markup = format!(
        "<div><Video src=\"{}\" loop=\"false\" playbackrate=\"1\"/></div>",
        video.to_string_lossy()
    );
    let (mut world, _) = world_with_video(&markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    {
        let mut video_state = world
            .resource_mut::<VideoState>();
let session = video_state
            .sessions
            .values_mut()
            .next()
            .expect("session");
        session.play();
        session.set_looping(true);
        session.set_speed(2.0);
    }

    acacia_ui_mount::ui_extension_system(&mut world);

    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert_eq!(session.state(), VideoPlaybackState::Playing);
    assert!(session.looping());
    assert_eq!(session.speed(), 2.0);

    std::fs::remove_file(video).ok();
}

/// The other half of the same rule: markup the author did change still lands,
/// whatever the session was doing.
#[test]
fn changed_markup_still_drives_the_session() {
    let video = write_temp_video("markup-drives");
    let markup = format!(
        "<div><Video src=\"{}\" loop=\"false\"/></div>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    set_video_value(&mut world, entity, "loop", "true");
    set_video_value(&mut world, entity, "playbackrate", "0.5");

    acacia_ui_mount::ui_extension_system(&mut world);

    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert!(session.looping());
    assert_eq!(session.speed(), 0.5);

    std::fs::remove_file(video).ok();
}

/// A clip handed over by the API is the one that plays, and it is opened once
/// rather than reopened every frame. The session carries the clip's catalog
/// key, which is the name the clip goes by.
#[test]
fn a_source_set_through_the_api_replaces_the_markup() {
    let authored = write_temp_video("api-source-authored");
    let markup = format!(
        "<div><Video id=\"clip\" src=\"{}\"/></div>",
        authored.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    let key = "project://assets/videos/api-source-asked.webm";
    let asked = acacia_core::AssetId::new();
    install_catalog_video(&mut world, key, asked, WEBM);
    acacia_ui_mount::ui_extension_system(&mut world);

    let token = {
        let mut state = world.resource_mut::<VideoState>();
        let mut surface = state
            .surface(VideoSurfaceId::authored(entity, "clip").token())
            .expect("the markup named it");
        surface.set_source(acacia_core::AssetRef::new(asked));
        surface.token()
    };

    acacia_ui_mount::ui_extension_system(&mut world);
    {
        let state = world.resource::<VideoState>();
        let session = state.sessions.values().next().expect("session");
        assert_eq!(session.clip().id(), asked);
        assert_eq!(session.src(), key);
    }
    let generation = world
        .resource::<VideoState>()
        .snapshot(token)
        .expect("surface")
        .generation;
    assert_eq!(generation, 2, "the authored source, then the asked-for one");

    acacia_ui_mount::ui_extension_system(&mut world);
    assert_eq!(
        world
            .resource::<VideoState>()
            .snapshot(token)
            .expect("surface")
            .generation,
        generation,
        "an unchanged request must not reopen the clip"
    );

    std::fs::remove_file(authored).ok();
}

/// A clip the asset server cannot find fails the surface the way a markup
/// `src` naming nothing does, and with no catalog key to go by the failure
/// names the clip by its asset id.
#[test]
fn a_clip_the_server_cannot_find_fails_the_surface() {
    let (mut world, entity) = world_with_video("<div><Video id=\"clip\"/></div>");
    acacia_ui_mount::ui_extension_system(&mut world);
    let missing = acacia_core::AssetId::new();
    let token = {
        let mut state = world.resource_mut::<VideoState>();
        let mut surface = state
            .surface(VideoSurfaceId::authored(entity, "clip").token())
            .expect("the markup named it");
        surface.set_source(acacia_core::AssetRef::new(missing));
        surface.token()
    };
    acacia_ui_mount::ui_extension_system(&mut world);

    let snapshot = world
        .resource::<VideoState>()
        .snapshot(token)
        .expect("the surface outlives its failure");
    assert_eq!(snapshot.readiness, VideoReadiness::Failed);
    let error = snapshot.last_error.expect("a failure says why");
    assert!(error.message().contains(&missing.to_string()), "{error:?}");
}

/// The other half of the same rule the transport follows: the document wins
/// again the moment the author names a different source.
#[test]
fn changed_markup_takes_the_source_back() {
    let first = write_temp_video("api-source-first");
    let third = write_temp_video("api-source-third");
    let markup = format!(
        "<div><Video id=\"clip\" src=\"{}\"/></div>",
        first.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    let asked = acacia_core::AssetId::new();
    install_catalog_video(&mut world, "project://assets/videos/api-source-asked-back.webm", asked, WEBM);
    acacia_ui_mount::ui_extension_system(&mut world);
    world
        .resource_mut::<VideoState>()
        .surface(VideoSurfaceId::authored(entity, "clip").token())
        .expect("the markup named it")
        .set_source(acacia_core::AssetRef::new(asked));
    acacia_ui_mount::ui_extension_system(&mut world);
    assert_eq!(
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .expect("session")
            .clip()
            .id(),
        asked
    );

    set_video_src(&mut world, entity, &third.to_string_lossy());
    acacia_ui_mount::ui_extension_system(&mut world);

    assert_eq!(
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .expect("session")
            .src(),
        third.to_string_lossy()
    );

    std::fs::remove_file(first).ok();
    std::fs::remove_file(third).ok();
}

/// Clearing takes the picture away and leaves the surface, which is what lets a
/// game hand it another source afterwards.
#[test]
fn a_cleared_source_blanks_the_surface_without_ending_it() {
    let video = write_temp_video("api-source-cleared");
    let markup = format!(
        "<div><Video id=\"clip\" src=\"{}\"/></div>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    acacia_ui_mount::ui_extension_system(&mut world);

    let token = {
        let mut state = world.resource_mut::<VideoState>();
        let mut surface = state
            .surface(VideoSurfaceId::authored(entity, "clip").token())
            .expect("the markup named it");
        surface.clear_source();
        surface.token()
    };
    acacia_ui_mount::ui_extension_system(&mut world);

    assert!(world.resource::<VideoState>().sessions.is_empty());
    let snapshot = world
        .resource::<VideoState>()
        .snapshot(token)
        .expect("the surface outlives the clip");
    assert_eq!(snapshot.state, VideoPlaybackState::Stopped);
    assert_eq!(snapshot.generation, 1, "it did play one source");

    let store = world.resource::<UIDocumentStore>();
    let canvas = store.get(entity).expect("canvas");
    assert!(canvas.dynamic_image_at(&world, video_index(&world, canvas)).is_none());

    std::fs::remove_file(video).ok();
}

/// A seek is a request the next tick applies, and this is what that buys: one
/// issued before the clip loaded still lands. There is no duration to clamp
/// against until then, and clamping against the zero a loading surface reports
/// would answer every such seek with zero.
///
/// Loaded from the catalog rather than from a temp file, because a file the
/// loader can read on the spot is `Ready` by the end of the first tick and
/// there is no loading surface to seek.
#[test]
fn a_seek_issued_while_the_source_is_loading_still_lands() {
    let key = "project://assets/videos/seek-while-loading.webm";
    let markup = format!("<div><Video id=\"clip\" src=\"{key}\"/></div>");
    let (mut world, entity) = world_with_video(&markup);
    let gate = install_gated_catalog_video(&mut world, key, acacia_core::AssetId::new(), WEBM);
    acacia_ui_mount::ui_extension_system(&mut world);

    assert_eq!(
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .expect("session")
            .readiness(),
        VideoReadiness::Loading,
        "the point of the test is a seek arriving before the clip does"
    );
    world
        .resource_mut::<VideoState>()
        .surface(VideoSurfaceId::authored(entity, "clip").token())
        .expect("surface")
        .seek(1.0e6);
    assert_eq!(
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .expect("session")
            .pending_seek(),
        Some(1.0e6)
    );
    gate.release();

    // `session.readiness()` reads the asset handle directly before a tick runs;
    // waiting for `selection()` as well ensures a tick has observed the loaded
    // clip and applied pending seeks.
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.readiness() == VideoReadiness::Ready && session.selection().is_some())
    });

    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert_eq!(session.pending_seek(), None);
    assert!(
        (session.position() - session.duration()).abs() < 1e-6,
        "a seek past the end is clamped against the duration the tick knows, \
         not against the zero the surface reported while loading: {} of {}",
        session.position(),
        session.duration()
    );
}

/// A source change is a new clip rather than a new position in the old one, so
/// the surface starts over. The transport a game left running belonged to the
/// clip that is gone.
#[test]
fn a_source_change_resets_the_transport() {
    let first = write_temp_video("reset-transport-first");
    let markup = format!(
        "<div><Video id=\"clip\" src=\"{}\"/></div>",
        first.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    let second = acacia_core::AssetId::new();
    install_catalog_video(&mut world, "project://assets/videos/reset-transport-second.webm", second, WEBM);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.readiness() == VideoReadiness::Ready)
    });

    {
        let mut video_state = world
            .resource_mut::<VideoState>();
let session = video_state
            .sessions
            .values_mut()
            .next()
            .expect("session");
        session.play();
        // These tests carry no `Time`, so nothing advances on its own.
        session.park_at(session.duration() * 0.5);
    }

    world
        .resource_mut::<VideoState>()
        .surface(VideoSurfaceId::authored(entity, "clip").token())
        .expect("surface")
        .set_source(acacia_core::AssetRef::new(second));
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| {
                session.clip().id() == second
                    && session.readiness() == VideoReadiness::Ready
                    && session.selection().is_some()
            })
    });

    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert_eq!(session.clip().id(), second);
    assert_eq!(session.position(), 0.0);
    assert_eq!(
        session.state(),
        VideoPlaybackState::Stopped,
        "markup that does not autoplay does not autoplay the replacement either"
    );

    std::fs::remove_file(first).ok();
}

/// A seek moves the clock and the soundtrack on the tick it is applied, and the
/// picture follows when its frame has decoded. Audio cannot wait for the
/// picture: it is the master clock, so holding it would stop time for as long
/// as the decode takes.
#[test]
fn a_seek_moves_the_clock_before_it_moves_the_picture() {
    let video = write_temp_video("seek-order");
    let _cleanup = RemoveOnDrop(video.clone());
    let markup = format!(
        "<div><Video src=\"{}\" autoplay=\"true\"/></div>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.presented().is_some())
    });

    let (duration, before) = {
        let state = world.resource::<VideoState>();
        let session = state.sessions.values().next().expect("session");
        (
            session.duration(),
            session.presented().expect("a picture").frame.pts,
        )
    };
    let target = duration * 0.5;
    control(&mut world, entity, |surface| surface.seek(target));

    acacia_ui_mount::ui_extension_system(&mut world);

    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert!(
        (session.position() - target).abs() < 1e-6,
        "the clock moved on the tick the seek was applied"
    );
    let presented = session
        .presented()
        .expect("the picture from before the seek is still there");
    assert!(
        (presented.frame.pts - before).abs() < 1e-9,
        "frame {} is not the one from before the seek at {before}",
        presented.frame.pts
    );
}
