// Transport driven from the document, and the rule that keeps the document from
// being the only thing that can drive it. Included rather than a module of its
// own, following `audio_sync.rs`: the helpers these tests share live in the
// parent file.

#[test]
fn seek_repositions_stream_and_publishes_status() {
    let video = write_temp_video("seek");
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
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
    {
        let canvas = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas");
        let node = canvas
            .dom
            .nodes
            .iter_mut()
            .find(|node| node.tag == VIDEO_TAG)
            .expect("video node");
        node.attributes
            .push(("data-seek".to_string(), target.to_string()));
    }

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

    let store = world.resource::<UiDocumentStore>();
    let node = store
        .get(entity)
        .expect("canvas")
        .dom
        .nodes
        .iter()
        .find(|node| node.tag == VIDEO_TAG)
        .expect("video node");
    assert!(!node.attributes.iter().any(|(key, _)| key == "data-seek"));
    assert!(node
        .attributes
        .iter()
        .any(|(key, _)| key == "data-duration"));

    std::fs::remove_file(video).ok();
}

#[test]
fn playing_again_after_end_restarts_from_zero() {
    let video = write_temp_video("restart-ended");
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    ui_video_system(&mut world);

    world
        .resource_mut::<VideoState>()
        .sessions
        .values_mut()
        .next()
        .expect("session")
        .park_ended();
    {
        let node = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas")
            .dom
            .nodes
            .iter_mut()
            .find(|node| node.tag == VIDEO_TAG)
            .expect("video node");
        set_node_attr(node, "data-playing", "true".to_string());
    }

    ui_video_system(&mut world);
    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert_eq!(session.state(), PlaybackState::Playing);
    assert_eq!(session.position(), 0.0);

    std::fs::remove_file(video).ok();
}

/// The transport API cannot be a contract while markup overwrites it every
/// frame, so markup is applied when it changes and not otherwise.
#[test]
fn unchanged_markup_does_not_undo_the_transport_api() {
    let video = write_temp_video("api-owns-transport");
    let markup = format!(
        "<Panel><Video src=\"{}\" loop=\"false\" playback-speed=\"1\" data-playing=\"false\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut world, _) = world_with_video(&markup);
    ui_video_system(&mut world);

    {
        let session = world
            .resource_mut::<VideoState>()
            .sessions
            .values_mut()
            .next()
            .expect("session");
        session.play();
        session.set_looping(true);
        session.set_speed(2.0);
    }

    ui_video_system(&mut world);

    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert_eq!(session.state(), PlaybackState::Playing);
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
        "<Panel><Video src=\"{}\" loop=\"false\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    ui_video_system(&mut world);

    {
        let node = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas")
            .dom
            .nodes
            .iter_mut()
            .find(|node| node.tag == VIDEO_TAG)
            .expect("video node");
        set_node_attr(node, "loop", "true".to_string());
        set_node_attr(node, "playback-speed", "0.5".to_string());
    }

    ui_video_system(&mut world);

    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert!(session.looping());
    assert_eq!(session.speed(), 0.5);

    std::fs::remove_file(video).ok();
}

/// A source handed over by the API is the one that plays, and it is opened once
/// rather than reopened every frame.
#[test]
fn a_source_set_through_the_api_replaces_the_markup() {
    let authored = write_temp_video("api-source-authored");
    let asked = write_temp_video("api-source-asked");
    let markup = format!(
        "<Panel><Video id=\"clip\" src=\"{}\"/></Panel>",
        authored.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    ui_video_system(&mut world);

    let token = {
        let state = world.resource_mut::<VideoState>();
        let mut surface = state
            .surface_by_element(entity, "clip")
            .expect("the markup named it");
        surface.set_source(asked.to_string_lossy().to_string());
        surface.token()
    };

    ui_video_system(&mut world);
    assert_eq!(
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .expect("session")
            .src(),
        asked.to_string_lossy()
    );
    let generation = world
        .resource::<VideoState>()
        .snapshot(token)
        .expect("surface")
        .generation;
    assert_eq!(generation, 2, "the authored source, then the asked-for one");

    ui_video_system(&mut world);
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
    std::fs::remove_file(asked).ok();
}

/// The other half of the same rule the transport follows: the document wins
/// again the moment the author names a different source.
#[test]
fn changed_markup_takes_the_source_back() {
    let first = write_temp_video("api-source-first");
    let asked = write_temp_video("api-source-asked-back");
    let third = write_temp_video("api-source-third");
    let markup = format!(
        "<Panel><Video id=\"clip\" src=\"{}\"/></Panel>",
        first.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    ui_video_system(&mut world);
    world
        .resource_mut::<VideoState>()
        .surface_by_element(entity, "clip")
        .expect("the markup named it")
        .set_source(asked.to_string_lossy().to_string());
    ui_video_system(&mut world);

    {
        let node = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas")
            .dom
            .nodes
            .iter_mut()
            .find(|node| node.tag == VIDEO_TAG)
            .expect("video node");
        set_node_attr(node, "src", third.to_string_lossy().to_string());
    }
    ui_video_system(&mut world);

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
    std::fs::remove_file(asked).ok();
    std::fs::remove_file(third).ok();
}

/// Clearing takes the picture away and leaves the surface, which is what lets a
/// game hand it another source afterwards.
#[test]
fn a_cleared_source_blanks_the_surface_without_ending_it() {
    let video = write_temp_video("api-source-cleared");
    let markup = format!(
        "<Panel><Video id=\"clip\" src=\"{}\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    ui_video_system(&mut world);

    let token = {
        let state = world.resource_mut::<VideoState>();
        let mut surface = state
            .surface_by_element(entity, "clip")
            .expect("the markup named it");
        surface.clear_source();
        surface.token()
    };
    ui_video_system(&mut world);

    assert!(world.resource::<VideoState>().sessions.is_empty());
    let snapshot = world
        .resource::<VideoState>()
        .snapshot(token)
        .expect("the surface outlives the clip");
    assert_eq!(snapshot.state, PlaybackState::Stopped);
    assert_eq!(snapshot.generation, 1, "it did play one source");

    let state_attr = world
        .resource::<UiDocumentStore>()
        .get(entity)
        .expect("canvas")
        .dom
        .nodes
        .iter()
        .find(|node| node.tag == VIDEO_TAG)
        .expect("video node")
        .attributes
        .iter()
        .find(|(key, _)| key == "data-state")
        .map(|(_, value)| value.clone());
    assert_eq!(state_attr.as_deref(), Some("stopped"));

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
    let markup = format!("<Panel><Video id=\"clip\" src=\"{key}\"/></Panel>");
    let (mut world, entity) = world_with_video(&markup);
    install_catalog_video(&mut world, key, acacia_core::AssetId::new(), WEBM);
    ui_video_system(&mut world);

    assert_eq!(
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .expect("session")
            .readiness(),
        Readiness::Loading,
        "the point of the test is a seek arriving before the clip does"
    );
    world
        .resource_mut::<VideoState>()
        .surface_by_element(entity, "clip")
        .expect("surface")
        .seek(1.0e6);

    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.readiness() == Readiness::Ready)
    });

    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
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
    let second = write_temp_video("reset-transport-second");
    let markup = format!(
        "<Panel><Video id=\"clip\" src=\"{}\"/></Panel>",
        first.to_string_lossy()
    );
    let (mut world, entity) = world_with_video(&markup);
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.readiness() == Readiness::Ready)
    });

    {
        let session = world
            .resource_mut::<VideoState>()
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
        .surface_by_element(entity, "clip")
        .expect("surface")
        .set_source(second.to_string_lossy().to_string());
    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| session.readiness() == Readiness::Ready)
    });

    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert_eq!(session.src(), second.to_string_lossy());
    assert_eq!(session.position(), 0.0);
    assert_eq!(
        session.state(),
        PlaybackState::Stopped,
        "markup that does not autoplay does not autoplay the replacement either"
    );

    std::fs::remove_file(first).ok();
    std::fs::remove_file(second).ok();
}

/// A seek moves the clock and the soundtrack on the tick it is applied, and the
/// picture follows when its frame has decoded. Audio cannot wait for the
/// picture: it is the master clock, so holding it would stop time for as long
/// as the decode takes.
#[test]
fn a_seek_moves_the_clock_before_it_moves_the_picture() {
    let video = write_temp_video("seek-order");
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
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
    {
        let canvas = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas");
        let node = canvas
            .dom
            .nodes
            .iter_mut()
            .find(|node| node.tag == VIDEO_TAG)
            .expect("video node");
        node.attributes
            .push(("data-seek".to_string(), target.to_string()));
    }

    ui_video_system(&mut world);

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
