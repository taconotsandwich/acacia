use acacia_audio::testing::MixerEngine;
use std::{env, ffi::OsString, fs, path::Path, time::Duration};

use acacia_app::App;
use acacia_audio::{AudioClock, AudioCommand, AudioConfig, AudioState, VoiceState};
use acacia_core::Asset;
use acacia_loader::{
    AssetLoaderPlugin, AssetServer, BinaryCatalog, Catalog, Compression, LocalProvider,
};
use acacia_ui::systems::{UICanvasBuildConfig, build_canvas_state_from_doc};
use acacia_ui::{RenderMode, UiDocumentStore};
use crossbeam_channel::Receiver;

use crate::{
    PlaybackState, VideoClip, VideoEventKind, VideoPlugin, VideoSnapshot, VideoState,
    VideoSurfaceId, VideoSurfaceToken,
};

mod build;
mod process_state;

const CATALOG_KEY: &str = "project://assets/videos/packed.webm";
const ELEMENT_ID: &str = "packed-video";
const AUDIO_FRAMES_PER_PUMP: usize = 240;
const AUDIO_CHANNELS: usize = 2;
const SIGNAL_TIMEOUT: Duration = Duration::from_secs(10);

#[test]
#[ignore = "builds a native package and drives packed video through its complete lifecycle"]
fn packed_catalog_drives_full_player_lifecycle() {
    let package = build::build_current_package();
    let catalog = packed_catalog(&package.data_dir);
    let playback_temp = DedicatedPlaybackTemp::override_process_temp();
    let process_baseline = process_state::ProcessBaseline::capture(&package.data_dir);
    let mut player = PlayerHarness::new(&package.data_dir, catalog);
    let idle_baseline = process_state::ProcessBaseline::capture(&package.data_dir);

    player.wait_until(
        "a decoded first frame with 64x64 dimensions",
        false,
        |player| {
            player.presented_interval().is_some_and(|frame| {
                (frame.width, frame.height) == (64, 64) && frame.pts.abs() <= f64::EPSILON
            }) && player.event_count(|kind| matches!(kind, VideoEventKind::Ready)) >= 1
        },
    );
    idle_baseline.assert_playback_worker_started();
    assert!(
        player.packed_clip_is_pathless(),
        "catalog-loaded clip retained a filesystem path instead of a MemorySource"
    );

    let initial_position = player.snapshot().position;
    player.wait_until("the playback position to advance", true, |player| {
        player.snapshot().position > initial_position
    });
    let advanced = player.snapshot();
    assert_eq!(advanced.state, PlaybackState::Playing);

    let (audio_cursor, audio_state) = player
        .mixer_voice()
        .expect("position advanced without an active mixer voice");
    assert!(
        audio_cursor > 0,
        "mixer voice was active but its sample cursor did not advance"
    );
    assert_eq!(audio_state, VoiceState::Playing);

    player.pause();
    player.pump(false);
    let paused_position = player.snapshot().position;
    let (paused_cursor, paused_voice_state) = player
        .mixer_voice()
        .expect("pause removed the mixer voice instead of pausing it");
    assert_eq!(paused_voice_state, VoiceState::Paused);
    for _ in 0..8 {
        player.pump(true);
    }
    let position_drift = (player.snapshot().position - paused_position).abs();
    assert!(
        position_drift <= f64::EPSILON,
        "pause did not hold the video position while the mixer clock advanced"
    );
    assert_eq!(
        player.mixer_voice().map(|voice| voice.0),
        Some(paused_cursor),
        "pause did not hold the mixer's own voice cursor"
    );

    player.play();
    player.wait_until(
        "resume to continue from the paused position",
        true,
        |player| {
            let snapshot = player.snapshot();
            snapshot.position > paused_position
                && player.mixer_voice().is_some_and(|(cursor, state)| {
                    cursor > paused_cursor && state == VoiceState::Playing
                })
        },
    );

    let duration = player.snapshot().duration;
    assert!(duration > 0.0, "loaded packed clip reported no duration");
    let seek_target = duration * 0.5;
    player.seek(seek_target);
    player.wait_until("SeekCompleted after the decoder landed", false, |player| {
        player.event_count(|kind| matches!(kind, VideoEventKind::SeekCompleted)) >= 1
    });
    let landed = player
        .presented_interval()
        .expect("SeekCompleted arrived without a presented frame");
    assert!(
        landed.pts <= seek_target && seek_target < landed.pts + landed.duration,
        "seek target {seek_target:.6}s landed outside frame interval [{:.6}, {:.6})",
        landed.pts,
        landed.pts + landed.duration
    );

    player.set_looping(true);
    let loop_seek_count = player.event_count(|kind| matches!(kind, VideoEventKind::SeekCompleted));
    let tail_target = duration - duration.min(0.01);
    player.seek(tail_target);
    player.wait_until("the pre-loop seek to land", false, |player| {
        player.event_count(|kind| matches!(kind, VideoEventKind::SeekCompleted)) > loop_seek_count
    });
    player.wait_until("the looping clip to wrap", true, |player| {
        player.event_count(|kind| matches!(kind, VideoEventKind::Looped)) == 1
    });
    let wrapped = player.snapshot();
    assert_eq!(wrapped.state, PlaybackState::Playing);
    assert!(
        wrapped.position < duration / 2.0,
        "loop event fired without wrapping near the beginning: position={:.6}, duration={duration:.6}",
        wrapped.position
    );
    let wrapped_position = wrapped.position;
    player.wait_until("playback to continue after the loop", true, |player| {
        let snapshot = player.snapshot();
        snapshot.state == PlaybackState::Playing && snapshot.position > wrapped_position
    });
    assert_eq!(
        player.event_count(|kind| matches!(kind, VideoEventKind::Ended)),
        0,
        "looping playback emitted Ended"
    );

    player.set_looping(false);
    let final_seek_count = player.event_count(|kind| matches!(kind, VideoEventKind::SeekCompleted));
    player.seek(tail_target);
    player.wait_until("the final non-looping seek to land", false, |player| {
        player.event_count(|kind| matches!(kind, VideoEventKind::SeekCompleted)) > final_seek_count
    });
    player.wait_until(
        "one Ended event from non-looping playback",
        true,
        |player| player.event_count(|kind| matches!(kind, VideoEventKind::Ended)) == 1,
    );
    assert_eq!(player.snapshot().state, PlaybackState::Stopped);
    for _ in 0..8 {
        player.pump(true);
    }
    assert_eq!(
        player.event_count(|kind| matches!(kind, VideoEventKind::Ended)),
        1,
        "non-looping playback emitted Ended more than once"
    );

    player.play();
    player.wait_until(
        "live playback immediately before App shutdown",
        false,
        |player| {
            player.snapshot().state == PlaybackState::Playing
                && !player
                    .app
                    .world
                    .resource::<VideoState>()
                    .sessions
                    .is_empty()
                && player
                    .mixer_voice()
                    .is_some_and(|(_, state)| state == VoiceState::Playing)
        },
    );
    player.shutdown_app();
    idle_baseline.assert_restored(&package.data_dir, "App::shutdown");
    drop(player);
    process_baseline.assert_restored(&package.data_dir, "dropping the player App");
    playback_temp.assert_empty_and_close();
    package
        .close()
        .expect("remove packed video staging directory without open handles");
}

fn packed_catalog(data_dir: &Path) -> BinaryCatalog {
    let path = data_dir.join("catalog.bin");
    let bytes = fs::read(&path)
        .unwrap_or_else(|error| panic!("read built catalog {}: {error}", path.display()));
    let catalog = BinaryCatalog::from_bytes(&bytes)
        .unwrap_or_else(|error| panic!("decode built catalog {}: {error}", path.display()));
    let entry = catalog
        .resolve_key(CATALOG_KEY)
        .unwrap_or_else(|| panic!("built catalog does not register key {CATALOG_KEY}"));
    assert_eq!(
        entry.type_name,
        <VideoClip as Asset>::TYPE_NAME,
        "built catalog registered the video key under the wrong asset type"
    );
    let group = catalog
        .group_descriptor(entry.content_group)
        .expect("built catalog video entry references a missing content group");
    assert_eq!(
        group.compression,
        Compression::None,
        "packed video group must be stored without recompressing the container"
    );
    assert!(
        data_dir.join(&group.file).is_file(),
        "built catalog points video key at missing group {}",
        group.file
    );
    catalog
}

#[derive(Clone, Copy, Debug)]
struct FrameInterval {
    width: u32,
    height: u32,
    pts: f64,
    duration: f64,
}

struct PlayerHarness {
    app: App,
    surface: VideoSurfaceToken,
    mixer: MixerEngine,
    commands: Receiver<AudioCommand>,
    output: Vec<f32>,
    sample_rate: u32,
}

impl PlayerHarness {
    fn new(data_dir: &Path, catalog: BinaryCatalog) -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(VideoPlugin);
        {
            let server = app.world.resource_mut::<AssetServer>();
            server.add_catalog(catalog);
            server.add_provider(LocalProvider::new(data_dir));
        }

        let config = AudioConfig::default();
        let mixer = MixerEngine::new_from_config(&config);
        let clock = AudioClock(mixer.clock_handle());
        let (command_tx, commands) = crossbeam_channel::bounded(config.command_queue_capacity);
        app.world
            .insert_resource(AudioState::new(command_tx, &config));
        app.world.insert_resource(clock);
        app.world.insert_resource(UiDocumentStore::new());

        let canvas = app.world.spawn();
        let markup = format!(
            "<Panel><Video id=\"{ELEMENT_ID}\" src=\"{CATALOG_KEY}\" autoplay=\"true\" /></Panel>"
        );
        app.world
            .resource_mut::<UiDocumentStore>()
            .insert(canvas, build_canvas(&markup));
        let surface = VideoSurfaceId::authored(canvas, ELEMENT_ID).token();
        let output = vec![0.0; AUDIO_FRAMES_PER_PUMP * AUDIO_CHANNELS];

        Self {
            app,
            surface,
            mixer,
            commands,
            output,
            sample_rate: config.sample_rate,
        }
    }

    fn pump(&mut self, advance_audio: bool) {
        self.app
            .world
            .resource::<AssetServer>()
            .process_dependencies();
        acacia_ui::ui_extension_system(&mut self.app.world);
        self.apply_audio_commands();
        if advance_audio {
            self.output.fill(0.0);
            self.mixer.render(
                &mut self.output,
                AUDIO_FRAMES_PER_PUMP,
                AUDIO_CHANNELS,
                self.sample_rate,
            );
            self.mixer.advance_clock(
                u64::try_from(AUDIO_FRAMES_PER_PUMP).expect("audio pump frame count fits u64"),
            );
            self.mixer.drain_reclaims();
        }
        if let Some(error) = self
            .app
            .world
            .resource::<VideoState>()
            .events
            .iter()
            .find(|event| matches!(event.kind, VideoEventKind::Error(_)))
        {
            panic!("packed video player emitted an error event: {error:?}");
        }
    }

    fn wait_until(
        &mut self,
        signal: &str,
        advance_audio: bool,
        mut condition: impl FnMut(&mut Self) -> bool,
    ) {
        let deadline = std::time::Instant::now() + SIGNAL_TIMEOUT;
        loop {
            self.pump(advance_audio);
            if condition(self) {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for {signal}; snapshot={:?}; events={:?}; mixer voices={:?}",
                self.snapshot(),
                self.app.world.resource::<VideoState>().events,
                self.mixer.active_voices
            );
            std::thread::yield_now();
        }
    }

    fn snapshot(&self) -> VideoSnapshot {
        self.app
            .world
            .resource::<VideoState>()
            .snapshot(self.surface)
            .expect("packed video surface remains addressable")
    }

    fn presented_interval(&self) -> Option<FrameInterval> {
        let state = self.app.world.resource::<VideoState>();
        let session = state.sessions.values().next()?;
        let frame = session.presented()?.frame;
        Some(FrameInterval {
            width: frame.width,
            height: frame.height,
            pts: frame.pts,
            duration: frame.duration,
        })
    }

    fn event_count(&self, predicate: impl Fn(&VideoEventKind) -> bool) -> usize {
        self.app
            .world
            .resource::<VideoState>()
            .events
            .iter()
            .filter(|event| predicate(&event.kind))
            .count()
    }

    fn mixer_voice(&self) -> Option<(usize, VoiceState)> {
        let voice = self.mixer.active_voices.iter().next()?;
        Some((voice.playback_position, voice.state))
    }

    fn pause(&mut self) {
        self.surface_mut().pause();
    }

    fn play(&mut self) {
        self.surface_mut().play();
    }

    fn seek(&mut self, seconds: f64) {
        self.surface_mut().seek(seconds);
    }

    fn set_looping(&mut self, looping: bool) {
        self.surface_mut().set_looping(looping);
    }

    fn surface_mut(&mut self) -> crate::VideoSurface<'_> {
        self.app
            .world
            .resource_mut::<VideoState>()
            .surface(self.surface)
            .expect("packed video surface remains addressable")
    }

    fn shutdown_app(&mut self) {
        self.app.shutdown().expect("video App shutdown succeeds");
        self.apply_audio_commands();
        assert!(
            self.app.world.resource::<VideoState>().sessions.is_empty(),
            "App::shutdown left a packed playback session alive"
        );
        assert!(
            self.mixer.active_voices.is_empty(),
            "App::shutdown left a packed mixer voice alive"
        );
    }

    fn apply_audio_commands(&mut self) {
        while let Ok(command) = self.commands.try_recv() {
            self.mixer.apply_command(command).unwrap();
        }
        self.mixer.drain_reclaims();
    }

    fn packed_clip_is_pathless(&self) -> bool {
        self.app
            .world
            .resource::<VideoState>()
            .sessions
            .values()
            .next()
            .and_then(|session| session.clip().get())
            .is_some_and(|clip| clip.source().path().is_none())
    }
}

struct DedicatedPlaybackTemp {
    directory: Option<tempfile::TempDir>,
    previous: Vec<(&'static str, Option<OsString>)>,
    restored: bool,
}

impl DedicatedPlaybackTemp {
    fn override_process_temp() -> Self {
        let directory = tempfile::Builder::new()
            .prefix("acacia-video-playback-temp-")
            .tempdir()
            .expect("create dedicated video playback temp directory");
        let previous = ["TMPDIR", "TMP", "TEMP"]
            .into_iter()
            .map(|key| (key, env::var_os(key)))
            .collect::<Vec<_>>();
        for (key, _) in &previous {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { env::set_var(key, directory.path()) };
        }
        assert_eq!(
            env::temp_dir()
                .canonicalize()
                .expect("canonicalize overridden process temp directory"),
            directory
                .path()
                .canonicalize()
                .expect("canonicalize dedicated playback temp directory"),
            "standard temporary paths did not resolve to the dedicated playback directory"
        );
        Self {
            directory: Some(directory),
            previous,
            restored: false,
        }
    }

    fn assert_empty_and_close(mut self) {
        let directory = self
            .directory
            .as_ref()
            .expect("dedicated playback temp directory remains owned");
        let mut entries = fs::read_dir(directory.path()).unwrap_or_else(|error| {
            panic!(
                "read dedicated playback temp directory {}: {error}",
                directory.path().display()
            )
        });
        assert!(
            entries.next().is_none(),
            "video playback left a temporary file in {}",
            directory.path().display()
        );
        self.restore_environment();
        self.directory
            .take()
            .expect("dedicated playback temp directory remains owned")
            .close()
            .expect("remove empty dedicated video playback temp directory");
    }

    fn restore_environment(&mut self) {
        if self.restored {
            return;
        }
        for (key, value) in &self.previous {
            match value {
                // FIXME: Audit that the environment access only happens in single-threaded code.
                Some(value) => unsafe { env::set_var(key, value) },
                // FIXME: Audit that the environment access only happens in single-threaded code.
                None => unsafe { env::remove_var(key) },
            }
        }
        self.restored = true;
    }
}

impl Drop for DedicatedPlaybackTemp {
    fn drop(&mut self) {
        self.restore_environment();
    }
}

fn build_canvas(markup: &str) -> acacia_ui::MountedUiInstance {
    let manifest =
        acacia_ui_compiler::assemble_authoring_manifest(&[crate::video_authoring_fragment()])
            .expect("video authoring manifest");
    let document = acacia_ui_compiler::compile_ui_document("test/video.html", markup, &manifest)
        .expect("video document compiles");
    build_canvas_state_from_doc(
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
    )
}
