#[test]
fn audio_clock_drives_video_and_seek_restarts_voice() {
    use acacia_app::App;
    use acacia_audio::{AudioClock, AudioPlugin};
    use acacia_loader::AssetLoaderPlugin;

    let video = write_temp_video("audio-sync");
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    app.add_plugin(crate::VideoPlugin);
    app.world.insert_resource(UiDocumentStore::new());

    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        video.to_string_lossy()
    );
    let document = parse_ui_document(&markup);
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

    ui_video_system(&mut app.world);
    assert!(app
        .world
        .resource::<VideoState>()
        .playbacks
        .values()
        .next()
        .expect("playback")
        .audio_voice
        .is_some());

    let rate = app.world.resource::<AudioClock>().0.sample_rate();
    app.world
        .resource::<AudioClock>()
        .0
        .advance(u64::from(rate) / 20);
    ui_video_system(&mut app.world);
    let clock = app
        .world
        .resource::<VideoState>()
        .playbacks
        .values()
        .next()
        .expect("playback")
        .clock;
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
    let paused_clock = app
        .world
        .resource::<VideoState>()
        .playbacks
        .values()
        .next()
        .expect("playback")
        .clock;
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
    let resumed_clock = app
        .world
        .resource::<VideoState>()
        .playbacks
        .values()
        .next()
        .expect("playback")
        .clock;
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
    let playback = state
        .playbacks
        .values()
        .next()
        .expect("playback");
    assert!((playback.clock - 0.01).abs() < 1e-6);
    assert!(playback.audio_voice.is_some());

    std::fs::remove_file(video).ok();
}
