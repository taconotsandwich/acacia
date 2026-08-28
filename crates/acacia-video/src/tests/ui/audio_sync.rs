/// Where the one session in this world has its clock.
fn position(world: &World) -> f64 {
    world
        .resource::<VideoState>()
        .sessions
        .values()
        .next()
        .expect("session")
        .position()
}

/// A world with a real mixer behind it, so the voice a surface holds is a voice
/// the audio engine was actually told about rather than a simulation.
fn audio_world(markup: &str) -> (acacia_app::App, acacia_core::Entity) {
    use acacia_app::App;
    use acacia_audio::AudioPlugin;
    use acacia_loader::AssetLoaderPlugin;

    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    app.add_plugin(crate::VideoPlugin);
    // A development host, reading its fixtures out of the temporary directory
    // -- see `world_with_video`.
    app.world
        .resource_mut::<VideoState>()
        .allow_filesystem_root(std::env::temp_dir());
    app.world.insert_resource(UiDocumentStore::new());

    let document = parse_ui_document(markup);
    let canvas = build_canvas_state_from_doc(
        &document,
        None,
        UICanvasBuildConfig {
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::WindowId::PRIMARY,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 1.0,
            world_size: [0.0, 0.0],
            depth_test: false,
            face_camera: false,
        },
    );
    let entity = app.world.spawn();
    app.world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, canvas);
    (app, entity)
}

/// The voice this world's one surface holds, and what it was last told.
fn voice(world: &World) -> Option<(u32, f32, u32, u8)> {
    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    session.audio.voice.map(|voice| {
        (
            voice,
            session.audio.volume,
            session.audio.bus,
            session.audio.priority,
        )
    })
}

#[test]
fn audio_clock_drives_video_and_seek_restarts_voice() {
    use acacia_audio::AudioClock;

    let video = write_temp_video("audio-sync");
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut app, entity) = audio_world(&markup);

    ui_video_system(&mut app.world);
    assert!(app
        .world
        .resource::<VideoState>()
        .sessions
        .values()
        .next()
        .expect("session")
        .audio
        .voice
        .is_some());

    let rate = app.world.resource::<AudioClock>().0.sample_rate();
    app.world
        .resource::<AudioClock>()
        .0
        .advance(u64::from(rate) / 20);
    ui_video_system(&mut app.world);
    let clock = position(&app.world);
    assert!((clock - 0.05).abs() < 1e-3);

    {
        let canvas = app
            .world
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
            .push(("data-playing".to_string(), "false".to_string()));
    }
    ui_video_system(&mut app.world);
    app.world
        .resource::<AudioClock>()
        .0
        .advance(u64::from(rate) / 10);
    ui_video_system(&mut app.world);
    let paused_clock = position(&app.world);
    assert!((paused_clock - 0.05).abs() < 1e-3);

    {
        let canvas = app
            .world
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
            .iter_mut()
            .find(|(key, _)| key == "data-playing")
            .expect("play state")
            .1 = "true".to_string();
    }
    ui_video_system(&mut app.world);
    let resumed_clock = position(&app.world);
    assert!((resumed_clock - paused_clock).abs() < 1e-3);

    {
        let canvas = app
            .world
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
            .push(("data-seek".to_string(), "0.01".to_string()));
    }
    ui_video_system(&mut app.world);
    let state = app.world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert!((session.position() - 0.01).abs() < 1e-6);
    assert!(session.audio.voice.is_some());

    std::fs::remove_file(video).ok();
}

/// Set on the surface these tests drive, which is the same call a game makes.
fn settings(
    app: &mut acacia_app::App,
    entity: acacia_core::Entity,
) -> crate::control::VideoSurface<'_> {
    app.world
        .resource_mut::<VideoState>()
        .surface_by_element(entity, "clip")
        .expect("surface")
}

/// A playing surface with sound, for the settings below to change.
fn playing_with_audio(tag: &str) -> (std::path::PathBuf, acacia_app::App, acacia_core::Entity) {
    let video = write_temp_video(tag);
    let markup = format!(
        "<Panel><Video id=\"clip\" src=\"{}\" autoplay=\"true\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut app, entity) = audio_world(&markup);
    ui_video_system(&mut app.world);
    assert!(voice(&app.world).is_some(), "a clip with sound holds a voice");
    (video, app, entity)
}

/// Switching audio off is not muting: the voice goes back to the mixer, which
/// is the point of having both. A surface with no voice has no master to
/// follow, so its clock falls back to engine time.
#[test]
fn disabling_audio_releases_the_voice_and_enabling_it_takes_one_back() {
    let (video, mut app, entity) = playing_with_audio("audio-enabled");

    settings(&mut app, entity).set_audio_enabled(false);
    ui_video_system(&mut app.world);
    assert!(voice(&app.world).is_none(), "the voice went back");

    settings(&mut app, entity).set_audio_enabled(true);
    ui_video_system(&mut app.world);
    assert!(voice(&app.world).is_some(), "and came back");

    std::fs::remove_file(video).ok();
}

/// Muting is a gain of zero rather than an absence, so the sample cursor the
/// video clock follows keeps running and unmuting does not have to find the
/// picture again.
#[test]
fn muting_keeps_the_voice_and_sets_its_gain_to_zero() {
    let (video, mut app, entity) = playing_with_audio("audio-mute");

    settings(&mut app, entity).set_volume(0.25);
    ui_video_system(&mut app.world);
    assert_eq!(voice(&app.world).expect("voice").1, 0.25);

    settings(&mut app, entity).set_muted(true);
    ui_video_system(&mut app.world);
    let (_, gain, _, _) = voice(&app.world).expect("a muted surface still holds its voice");
    assert_eq!(gain, 0.0);

    settings(&mut app, entity).set_muted(false);
    ui_video_system(&mut app.world);
    assert_eq!(
        voice(&app.world).expect("voice").1,
        0.25,
        "unmuting returns the gain that was set, not full volume"
    );

    std::fs::remove_file(video).ok();
}

/// A bus and a priority are chosen when a voice starts and cannot be handed to
/// one already running, so changing either restarts it.
#[test]
fn a_bus_or_priority_change_restarts_the_voice_on_the_new_one() {
    let (video, mut app, entity) = playing_with_audio("audio-bus");
    let (started_as, gain, bus, priority) = voice(&app.world).expect("voice");
    assert_eq!(
        (gain, bus, priority),
        (1.0, 0, 200),
        "the defaults are what the routing hardcoded before this existed"
    );

    settings(&mut app, entity).set_audio_bus(3);
    settings(&mut app, entity).set_audio_priority(10);
    ui_video_system(&mut app.world);

    let (still, _, bus, priority) =
        voice(&app.world).expect("the voice was restarted, not dropped");
    assert_eq!((bus, priority), (3, 10));
    assert_eq!(
        still, started_as,
        "the voice id is the surface's, so a restart reuses it"
    );

    std::fs::remove_file(video).ok();
}

/// The settings belong to the surface, so a source change does not reset them.
/// A game that turned a surface down is talking about the surface.
#[test]
fn the_audio_settings_outlive_the_source_they_were_set_on() {
    let (first, mut app, entity) = playing_with_audio("audio-outlives-first");

    settings(&mut app, entity).set_volume(0.5);
    ui_video_system(&mut app.world);
    assert_eq!(voice(&app.world).expect("voice").1, 0.5);

    let second = write_temp_video("audio-outlives-second");
    settings(&mut app, entity).set_source(second.to_string_lossy().to_string());
    ui_video_system(&mut app.world);
    ui_video_system(&mut app.world);

    let token = VideoSurfaceId::authored(entity, "clip").token();
    let state = app.world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    assert_eq!(session.src(), second.to_string_lossy());
    assert_eq!(
        state.snapshot(token).expect("snapshot").audio.volume(),
        0.5,
        "the surface was turned down, not the clip"
    );
    assert_eq!(
        voice(&app.world).expect("voice").1,
        0.5,
        "and the new clip's voice was started at it"
    );

    std::fs::remove_file(first).ok();
    std::fs::remove_file(second).ok();
}
