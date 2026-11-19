struct TestAudioRenderer(std::sync::Mutex<acacia_audio::testing::MixerEngine>);
impl acacia_ecs::Resource for TestAudioRenderer {}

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

    let manifest =
        acacia_ui_compiler::assemble_authoring_manifest(&[crate::video_authoring_fragment()])
            .expect("video authoring manifest");
    let document = acacia_ui_compiler::compile_ui_document("test/video.html", markup, &manifest)
        .expect("video document compiles");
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

fn wait_for_voice(app: &mut acacia_app::App) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        acacia_ui::ui_extension_system(&mut app.world);
        if voice(&app.world).is_some() {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the soundtrack worker did not prime its cold-start ring"
        );
        std::thread::yield_now();
    }
}

fn capture_audio_commands(
    app: &mut acacia_app::App,
) -> crossbeam_channel::Receiver<acacia_audio::AudioCommand> {
    let capacity = app
        .world
        .resource::<acacia_audio::AudioConfig>()
        .command_queue_capacity;
    capture_audio_commands_with_capacity(app, capacity)
}

fn capture_audio_commands_with_capacity(
    app: &mut acacia_app::App,
    capacity: usize,
) -> crossbeam_channel::Receiver<acacia_audio::AudioCommand> {
    let config = app.world.resource::<acacia_audio::AudioConfig>().clone();
    let (command_tx, command_rx) = crossbeam_channel::bounded(capacity);
    app.world
        .insert_resource(TestAudioRenderer(std::sync::Mutex::new(
            acacia_audio::testing::MixerEngine::new_from_config(&config),
        )));
    *app.world.resource_mut::<acacia_audio::AudioState>() =
        acacia_audio::AudioState::new(command_tx, &config);
    command_rx
}

fn apply_audio_commands(
    app: &mut acacia_app::App,
    command_rx: &crossbeam_channel::Receiver<acacia_audio::AudioCommand>,
) {
    while let Ok(command) = command_rx.try_recv() {
        app.world
            .resource_mut::<TestAudioRenderer>()
            .0
            .get_mut()
            .unwrap()
            .apply_command(command)
            .unwrap();
    }
}

#[test]
fn consumed_audio_drives_video_while_device_clock_gaps_do_not_and_seek_flushes_the_voice() {
    use acacia_audio::AudioClock;

    let video = write_temp_video("audio-sync");
    let markup = format!(
        "<Panel><Video src=\"{}\" autoplay=\"true\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut app, entity) = audio_world(&markup);
    let command_rx = capture_audio_commands(&mut app);

    wait_for_voice(&mut app);
    apply_audio_commands(&mut app, &command_rx);
    let (started_voice, _, _, _) = voice(&app.world).expect("voice");
    let started_generation = app
        .world
        .resource::<VideoState>()
        .sessions
        .values()
        .next()
        .expect("session")
        .audio
        .stream
        .as_ref()
        .expect("audio stream")
        .generation();

    let rate = app.world.resource::<AudioClock>().0.sample_rate();
    app.world
        .resource::<AudioClock>()
        .0
        .advance(u64::from(rate) / 20);
    acacia_ui::ui_extension_system(&mut app.world);
    assert_eq!(
        position(&app.world),
        0.0,
        "device time without audio must not advance video"
    );
    {
        let renderer = app.world.resource_mut::<TestAudioRenderer>();
        let mixer = renderer.0.get_mut().unwrap();
        mixer
            .prepare_render(acacia_audio::RenderLimits::new(2400, 1), rate)
            .unwrap();
        mixer.render(&mut [0.0; 2400], 2400, 1, rate);
    }
    acacia_ui::ui_extension_system(&mut app.world);
    let clock = position(&app.world);
    assert!((clock - 0.05).abs() < 1e-3);

    control(&mut app.world, entity, |surface| surface.pause());
    acacia_ui::ui_extension_system(&mut app.world);
    app.world
        .resource::<AudioClock>()
        .0
        .advance(u64::from(rate) / 10);
    acacia_ui::ui_extension_system(&mut app.world);
    let paused_clock = position(&app.world);
    assert!((paused_clock - 0.05).abs() < 1e-3);

    control(&mut app.world, entity, |surface| surface.play());
    acacia_ui::ui_extension_system(&mut app.world);
    let resumed_clock = position(&app.world);
    assert!((resumed_clock - paused_clock).abs() < 1e-3);

    control(&mut app.world, entity, |surface| surface.seek(0.01));
    acacia_ui::ui_extension_system(&mut app.world);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        acacia_ui::ui_extension_system(&mut app.world);
        let state = app.world.resource::<VideoState>();
        let session = state.sessions.values().next().expect("session");
        let stream = session.audio.stream.as_ref().expect("audio stream");
        if stream.generation() != started_generation && stream.is_primed() {
            assert!((session.position() - 0.01).abs() < 1e-6);
            assert_eq!(session.audio.voice, Some(started_voice));
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the seek generation did not prime"
        );
        drop(state);
        std::thread::yield_now();
    }

    std::fs::remove_file(video).ok();
}

#[test]
fn seeking_after_the_mixer_reaches_eos_starts_a_fresh_stream() {
    use acacia_audio::{RenderLimits, VoiceId};

    const RENDER_FRAMES: usize = 1_024;
    const SAMPLE_RATE: u32 = 48_000;

    let video = write_temp_video("audio-seek-after-eos");
    let markup = format!(
        "<Panel><Video id=\"clip\" src=\"{}\" autoplay=\"true\"/></Panel>",
        video.to_string_lossy()
    );
    let (mut app, entity) = audio_world(&markup);
    let command_rx = capture_audio_commands(&mut app);

    wait_for_voice(&mut app);
    apply_audio_commands(&mut app, &command_rx);
    let voice_id = voice(&app.world).expect("initial voice").0;
    assert!(
        app.world
            .resource::<TestAudioRenderer>()
            .0
            .lock()
            .unwrap()
            .active_voices
            .contains_key(&VoiceId(voice_id))
    );

    let duration = app
        .world
        .resource::<VideoState>()
        .sessions
        .values()
        .next()
        .expect("session")
        .duration();
    settings(&mut app, entity).seek((duration - 0.01).max(0.0));

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        acacia_ui::ui_extension_system(&mut app.world);
        apply_audio_commands(&mut app, &command_rx);
        let ready = app
            .world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .and_then(|session| session.audio.stream.as_ref())
            .is_some_and(|stream| stream.ended() && stream.is_active());
        if ready {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the near-end seek did not prime"
        );
        std::thread::yield_now();
    }

    let mut output = [0.0; RENDER_FRAMES];
    let renderer = app.world.resource_mut::<TestAudioRenderer>();
    let mixer = renderer.0.get_mut().unwrap();
    mixer
        .prepare_render(RenderLimits::new(RENDER_FRAMES, 1), SAMPLE_RATE)
        .unwrap();
    mixer.render(&mut output, RENDER_FRAMES, 1, SAMPLE_RATE);
    assert!(!mixer.active_voices.contains_key(&VoiceId(voice_id)));
    assert_eq!(mixer.drain_reclaims(), 1);
    assert!(
        !app.world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .expect("session")
            .audio
            .stream
            .as_ref()
            .expect("ended stream")
            .is_active()
    );

    settings(&mut app, entity).seek(0.0);
    acacia_ui::ui_extension_system(&mut app.world);
    apply_audio_commands(&mut app, &command_rx);
    assert_eq!(position(&app.world), 0.0);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        acacia_ui::ui_extension_system(&mut app.world);
        apply_audio_commands(&mut app, &command_rx);
        let replaying = app
            .world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .is_some_and(|session| {
                session.audio.voice == Some(voice_id)
                    && session
                        .audio
                        .stream
                        .as_ref()
                        .is_some_and(|stream| stream.is_active())
            });
        if replaying {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "seek after mixer EOS did not restart the voice"
        );
        std::thread::yield_now();
    }

    assert!(position(&app.world) < duration);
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
    wait_for_voice(&mut app);
    assert!(
        voice(&app.world).is_some(),
        "a clip with sound holds a voice"
    );
    (video, app, entity)
}

/// Switching audio off is not muting: the voice goes back to the mixer, which
/// is the point of having both. A surface with no voice has no master to
/// follow, so its clock falls back to engine time.
#[test]
fn disabling_audio_releases_the_voice_and_enabling_it_takes_one_back() {
    let (video, mut app, entity) = playing_with_audio("audio-enabled");

    settings(&mut app, entity).set_audio_enabled(false);
    acacia_ui::ui_extension_system(&mut app.world);
    assert!(voice(&app.world).is_none(), "the voice went back");

    settings(&mut app, entity).set_audio_enabled(true);
    wait_for_voice(&mut app);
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
    acacia_ui::ui_extension_system(&mut app.world);
    assert_eq!(voice(&app.world).expect("voice").1, 0.25);

    settings(&mut app, entity).set_muted(true);
    acacia_ui::ui_extension_system(&mut app.world);
    let (_, gain, _, _) = voice(&app.world).expect("a muted surface still holds its voice");
    assert_eq!(gain, 0.0);

    settings(&mut app, entity).set_muted(false);
    acacia_ui::ui_extension_system(&mut app.world);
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
    wait_for_voice(&mut app);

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
    acacia_ui::ui_extension_system(&mut app.world);
    assert_eq!(voice(&app.world).expect("voice").1, 0.5);

    let second = write_temp_video("audio-outlives-second");
    settings(&mut app, entity).set_source(second.to_string_lossy().to_string());
    acacia_ui::ui_extension_system(&mut app.world);
    acacia_ui::ui_extension_system(&mut app.world);
    wait_for_voice(&mut app);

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

#[test]
fn a_full_audio_queue_defers_the_stream_seek_until_pause_is_queued() {
    use acacia_audio::{AudioCommand, VoiceId};

    let (video, mut app, entity) = playing_with_audio("audio-seek-queue-full");
    let started_voice = voice(&app.world).expect("voice").0;
    let started_generation = app
        .world
        .resource::<VideoState>()
        .sessions
        .values()
        .next()
        .and_then(|session| session.audio.stream.as_ref())
        .expect("audio stream")
        .generation();
    let command_rx = capture_audio_commands_with_capacity(&mut app, 1);
    app.world
        .resource::<acacia_audio::AudioState>()
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .expect("fill the one-command queue");

    settings(&mut app, entity).seek(0.01);
    acacia_ui::ui_extension_system(&mut app.world);
    {
        let state = app.world.resource::<VideoState>();
        let session = state.sessions.values().next().expect("session");
        assert_eq!(session.audio.pending_seek, Some(0.01));
        assert_eq!(
            session
                .audio
                .stream
                .as_ref()
                .expect("audio stream")
                .generation(),
            started_generation
        );
    }

    command_rx.try_recv().expect("drain the queue filler");
    acacia_ui::ui_extension_system(&mut app.world);
    assert!(matches!(
        command_rx.try_recv(),
        Ok(AudioCommand::PauseVoice { voice_id }) if voice_id == VoiceId(started_voice)
    ));
    assert!(
        app.world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .expect("session")
            .audio
            .pending_seek
            .is_none()
    );

    std::fs::remove_file(video).ok();
}

#[test]
fn source_replacement_waits_for_the_old_voice_stop_queue_slot() {
    use acacia_audio::{AudioCommand, VoiceId};

    let (first, mut app, entity) = playing_with_audio("audio-replace-queue-first");
    let old_src = first.to_string_lossy().to_string();
    let old_voice = voice(&app.world).expect("voice").0;
    let command_rx = capture_audio_commands_with_capacity(&mut app, 1);
    app.world
        .resource::<acacia_audio::AudioState>()
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .expect("fill the one-command queue");
    let second = write_temp_video("audio-replace-queue-second");

    settings(&mut app, entity).set_source(second.to_string_lossy().to_string());
    acacia_ui::ui_extension_system(&mut app.world);
    let state = app.world.resource::<VideoState>();
    let retained = state
        .sessions
        .values()
        .next()
        .expect("old session retained");
    assert_eq!(retained.src(), old_src);
    assert_eq!(retained.audio.voice, Some(old_voice));
    drop(state);

    command_rx.try_recv().expect("drain the queue filler");
    acacia_ui::ui_extension_system(&mut app.world);
    assert!(matches!(
        command_rx.try_recv(),
        Ok(AudioCommand::StopVoice { voice_id, .. }) if voice_id == VoiceId(old_voice)
    ));
    assert_eq!(
        app.world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .expect("replacement session")
            .src(),
        second.to_string_lossy()
    );

    std::fs::remove_file(first).ok();
    std::fs::remove_file(second).ok();
}

#[test]
fn missing_audio_state_preserves_a_voice_until_it_can_be_stopped() {
    let (video, mut app, entity) = playing_with_audio("audio-missing-state-stop");
    let voice_id = voice(&app.world).expect("voice").0;
    let audio_state = app
        .world
        .remove_resource::<acacia_audio::AudioState>()
        .expect("audio state");

    settings(&mut app, entity).set_audio_enabled(false);
    acacia_ui::ui_extension_system(&mut app.world);
    assert_eq!(
        voice(&app.world).expect("voice ownership retained").0,
        voice_id
    );

    app.world.insert_resource(audio_state);
    acacia_ui::ui_extension_system(&mut app.world);
    assert!(voice(&app.world).is_none());

    std::fs::remove_file(video).ok();
}
