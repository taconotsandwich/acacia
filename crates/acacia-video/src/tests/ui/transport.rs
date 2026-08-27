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

    update_until(&mut world, |world| {
        world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .and_then(|session| session.presented())
            .is_some_and(|presented| presented.frame.pts <= target + 1e-6)
    });

    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert!((session.position() - target).abs() < 1e-6);
    let presented = session.presented().expect("frame after seek");
    assert!(presented.frame.pts <= target + 1e-6);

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
