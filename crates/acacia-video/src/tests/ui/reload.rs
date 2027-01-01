// Hot reload: the clip behind a surface's handle is replaced under it. The
// policy these hold to is stated on `crate::session`.

/// One surface playing the fixture out of the catalog, plus the handle its
/// clip sits behind -- reloading that handle is what a hot reload does.
fn playing_surface(tag: &str) -> (World, VideoSurfaceId, acacia_loader::Handle<VideoClip>) {
    let key = format!("project://assets/videos/{tag}.webm");
    let asset_id = acacia_core::AssetId::new();
    let markup = format!(
        "<div name=\"root\"><Video name=\"screen\" src=\"{key}\" autoplay=\"true\" /></div>"
    );
    let (mut world, _entity) = world_with_video(&markup);
    install_catalog_video(&mut world, &key, asset_id, WEBM);

    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.presented().is_some())
    });

    let (id, handle) = {
        let state = world.resource::<VideoState>();
        let (id, session) = state.sessions.iter().next().expect("session");
        (id.clone(), session.clip().clone())
    };
    (world, id, handle)
}

/// Swap the media behind the handle and run until the session is decoding it.
fn reload_clip(world: &mut World, id: &VideoSurfaceId, handle: &acacia_loader::Handle<VideoClip>) {
    assert!(acacia_loader::engine::handle_reload_with(
        handle,
        VideoClip::from_bytes_internal(WEBM).expect("replacement clip"),
    ));
    let replacement = handle.get().expect("replacement loaded");
    update_until(world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .get(id)
            .and_then(|session| session.stream())
            .is_some_and(|stream| stream.matches_clip(&replacement))
    });
}

/// Forget what has been reported so far, so a test reads only the events its
/// reload produced.
fn clear_events(world: &mut World) {
    let mut state = world.resource_mut::<VideoState>();
    let count = state.events.len();
    state.events.drain_front(count);
}

fn source_change_events(state: &VideoState) -> Vec<(VideoEventKind, u32)> {
    state
        .events
        .iter()
        .filter(|event| {
            matches!(
                event.kind,
                VideoEventKind::SourceReplaced | VideoEventKind::SourceLoading
            )
        })
        .map(|event| (event.kind, event.generation))
        .collect()
}

fn park(world: &mut World, id: &VideoSurfaceId, seconds: f64) {
    world
        .resource_mut::<VideoState>()
        .sessions
        .get_mut(id)
        .expect("session")
        .park_at(seconds);
}

fn surface_position(world: &World, id: &VideoSurfaceId) -> f64 {
    world
        .resource::<VideoState>()
        .sessions
        .get(id)
        .expect("session")
        .position()
}

/// The reload is the author changing the media, not a viewer touching the
/// controls: a clip that was playing goes on playing from where it was.
///
/// The mark is written straight onto the clock because these tests carry no
/// `Time` resource, so `dt` is zero and nothing advances on its own -- which
/// is what lets the position be compared exactly rather than within a frame.
#[test]
fn a_hot_reload_keeps_the_transport_and_the_position() {
    const MARK: f64 = 0.037;
    let (mut world, id, handle) = playing_surface("reload-transport");
    park(&mut world, &id, MARK);
    assert_eq!(
        world
            .resource::<VideoState>()
            .sessions
            .get(&id)
            .expect("session")
            .state(),
        VideoPlaybackState::Playing
    );

    reload_clip(&mut world, &id, &handle);

    let state = world.resource::<VideoState>();
    let session = state.sessions.get(&id).expect("session");
    assert_eq!(
        session.state(),
        VideoPlaybackState::Playing,
        "a reload must not pause a clip nobody paused"
    );
    assert_eq!(
        session.position(),
        MARK,
        "the position survives in absolute time"
    );
}

/// A reload that trims the clip past where the surface was sitting leaves it
/// on the new last frame rather than beyond the end of the media.
///
/// The replacement here is the same length as the original, so the clock is
/// parked past it first: what is under test is the clamp, and a shorter
/// fixture would only be a second way of arranging the same arithmetic.
#[test]
fn a_reload_that_trims_past_the_position_clamps_it() {
    let (mut world, id, handle) = playing_surface("reload-clamp");
    let duration = world
        .resource::<VideoState>()
        .sessions
        .get(&id)
        .expect("session")
        .duration();
    assert!(duration > 0.0, "the fixture has a length");
    world
        .resource_mut::<VideoState>()
        .sessions
        .get_mut(&id)
        .expect("session")
        .pause();
    park(&mut world, &id, duration * 4.0);

    reload_clip(&mut world, &id, &handle);

    assert_eq!(
        surface_position(&world, &id),
        duration,
        "a paused surface holds the replacement's last frame"
    );
}

/// The surface's source generation moves, and the reload is reported as what
/// it is: the generation that ended, then the one that arrived.
#[test]
fn a_hot_reload_is_reported_as_a_source_change() {
    let (mut world, id, handle) = playing_surface("reload-events");
    let before = world
        .resource::<VideoState>()
        .snapshot(id.surface())
        .expect("snapshot")
        .generation;
    clear_events(&mut world);

    reload_clip(&mut world, &id, &handle);

    let state = world.resource::<VideoState>();
    let after = state.snapshot(id.surface()).expect("snapshot").generation;
    assert_eq!(after, before + 1, "a reload is a source the surface had");

    let reported = source_change_events(&state);
    assert_eq!(
        reported,
        vec![
            (VideoEventKind::SourceReplaced, before),
            (VideoEventKind::SourceLoading, after),
        ],
        "each event carries the generation it is about"
    );
}

#[test]
fn a_hidden_hot_reload_before_first_decode_advances_the_source_generation() {
    let key = "project://assets/videos/reload-hidden.webm";
    let asset_id = acacia_core::AssetId::new();
    let markup = format!("<div><Video id=\"hidden\" src=\"{key}\" autoplay=\"true\" /></div>");
    let (mut world, entity) = world_with_video(&markup);
    install_catalog_video(&mut world, key, asset_id, WEBM);
    hide_video(&mut world, entity, true);

    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| {
                session.clip().get().is_some()
                    && !session.picture_wanted()
                    && session.stream().is_none()
            })
    });
    // `clip().get()` reads the handle directly, so tick once more after it is
    // loaded to ensure `tick_loaded` has recorded the initial clip while hidden.
    acacia_ui_mount::ui_extension_system(&mut world);
    let (id, handle, before) = {
        let state = world.resource::<VideoState>();
        let (id, session) = state.sessions.iter().next().expect("hidden session");
        assert!(!session.picture_wanted());
        assert!(session.stream().is_none());
        (
            id.clone(),
            session.clip().clone(),
            state.snapshot(id.surface()).expect("snapshot").generation,
        )
    };
    clear_events(&mut world);

    assert!(acacia_loader::engine::handle_reload_with(
        &handle,
        VideoClip::from_bytes_internal(FULL_RANGE).expect("replacement clip"),
    ));
    let replacement = handle.get().expect("replacement loaded");
    acacia_ui_mount::ui_extension_system(&mut world);

    let state = world.resource::<VideoState>();
    let session = state.sessions.get(&id).expect("hidden session survives");
    assert!(session.stream().is_none(), "hidden reload opened a decoder");
    let after = state.snapshot(id.surface()).expect("snapshot").generation;
    assert_eq!(after, before + 1, "hidden reload kept the old generation");
    assert_eq!(
        source_change_events(&state),
        vec![
            (VideoEventKind::SourceReplaced, before),
            (VideoEventKind::SourceLoading, after),
        ]
    );
    drop(state);

    hide_video(&mut world, entity, false);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .get(&id)
            .is_some_and(|session| {
                session
                    .stream()
                    .is_some_and(|stream| stream.matches_clip(&replacement))
                    && session.presented().is_some_and(|presented| {
                        presented.frame.color.range == crate::decode::ColorRange::Full
                    })
            })
    });
}

#[test]
fn retargeting_an_earlier_surface_preserves_the_shared_file_watcher() {
    let earlier = write_temp_video("reload-watcher-earlier");
    let shared = write_temp_video("reload-watcher-shared");
    let earlier_src = earlier.to_string_lossy().into_owned();
    let shared_src = shared.to_string_lossy().into_owned();
    let markup = format!(
        "<div><Video id=\"earlier\" src=\"{earlier_src}\" autoplay=\"true\" />\
         <Video id=\"existing\" src=\"{shared_src}\" autoplay=\"true\" /></div>"
    );
    let (mut world, entity) = world_with_video(&markup);
    update_until(&mut world, |world| {
        let state = world.resource::<VideoState>();
        state.sessions.len() == 2
            && state
                .sessions
                .values()
                .all(|session| session.presented().is_some())
    });

    std::fs::write(&shared, FULL_RANGE).expect("replace shared source file");
    set_video_src(&mut world, entity, &shared_src);
    update_until(&mut world, |world| {
        let state = world.resource::<VideoState>();
        let shared_sessions: Vec<_> = state
            .sessions
            .values()
            .filter(|session| session.src() == shared_src)
            .collect();
        shared_sessions.len() == 2
            && shared_sessions.iter().all(|session| {
                session.presented().is_some_and(|presented| {
                    presented.frame.color.range == crate::decode::ColorRange::Full
                })
            })
    });

    let state = world.resource::<VideoState>();
    let asset_ids: Vec<_> = state
        .sessions
        .values()
        .map(|session| session.clip().id())
        .collect();
    assert_eq!(asset_ids.len(), 2);
    assert_eq!(asset_ids[0], asset_ids[1], "shared path used two handles");
    drop(state);
    std::fs::remove_file(earlier).expect("remove earlier source");
    std::fs::remove_file(shared).expect("remove shared source");
}

/// The replacement's first frame is a first frame: the surface reports itself
/// ready for the clip it is now showing, and the wait for that frame is
/// loading rather than a decoder falling behind.
#[test]
fn a_hot_reload_reports_the_replacement_as_ready() {
    let (mut world, id, handle) = playing_surface("reload-ready");
    clear_events(&mut world);

    reload_clip(&mut world, &id, &handle);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .events
            .iter()
            .any(|event| matches!(event.kind, VideoEventKind::Ready))
    });

    let state = world.resource::<VideoState>();
    let ready = state
        .events
        .iter()
        .find(|event| matches!(event.kind, VideoEventKind::Ready))
        .expect("the replacement reports itself ready");
    assert_eq!(
        ready.generation,
        state.snapshot(id.surface()).expect("snapshot").generation,
        "the readiness is about the clip that arrived"
    );
    assert!(
        !state
            .events
            .iter()
            .any(|event| matches!(event.kind, VideoEventKind::Stalled)),
        "the wait for a replacement's first frame is loading, not a stall"
    );
}
