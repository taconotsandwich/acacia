use acacia_app::App;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use acacia_audio_device::state::output::secondary::CAPACITY_FRAMES;
use acacia_audio_device::state::output::secondary::SinkKind;
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_mixer::{AudioOutputMode, schema::output::SecondaryOutputConfig};
use acacia_audio_pcm::{AudioPcmOptions, AudioPcmStatus};

use crate::{AudioInspection, AudioLiveContext, AudioLiveEdit, AudioPlugin};
use acacia_audio_core::{AudioChannelMixMatrix, AudioClip, AudioSpeakerLayout};
use acacia_audio_mixer::{backend::AudioBackend, state::options::AudioPlayOptions};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

const FRAMES: usize = 256;

fn offline_app() -> App {
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    app
}

fn config(name: &str, bus: &str, volume_db: f32) -> SecondaryOutputConfig {
    SecondaryOutputConfig {
        name: name.into(),
        bus: bus.into(),
        device: None,
        backend: None,
        volume_db,
    }
}

fn tone(hertz: f32, amplitude: f32) -> AudioClip {
    let samples: Vec<f32> = (0..48_000)
        .map(|frame| amplitude * (frame as f32 * hertz * std::f32::consts::TAU / 48_000.0).sin())
        .collect();
    AudioClip::buffered(samples.into(), 48_000, 1, 48_000, 1.0)
}

fn play_on(app: &mut App, bus: &str, clip: &AudioClip) {
    let bus = app.world.resource::<AudioMixer>().find_bus(bus).unwrap();
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(
            clip,
            &AudioPlayOptions {
                bus,
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
}

fn open(app: &mut App, config: &SecondaryOutputConfig) -> Result<(), AudioError> {
    open_as(app, config, SinkKind::Caller)
}

fn open_as(app: &mut App, config: &SecondaryOutputConfig, kind: SinkKind) -> Result<(), AudioError> {
    let resources = app.world.resources();
    let mut audio_audio = resources.borrow_mut::<Audio>().unwrap();
    let audio = AudioState::of_mut(&mut audio_audio);
    let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
    audio.open_secondary(&mut mixer, config, kind)
}

fn render_main(app: &App, frames: usize) -> Vec<f32> {
    AudioState::of(&app.world.resource::<Audio>()).render(frames).unwrap()
}

fn read_all(app: &App, name: &str) -> Vec<f32> {
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let channels = usize::from(audio.mix_format().unwrap().channels);
    let mut output = vec![0.0; 4096 * channels];
    let frames = audio.read_secondary_output(name, &mut output).unwrap();
    output.truncate(frames * channels);
    output
}

#[test]
fn offline_renders_the_main_and_the_secondary_output() {
    let (music, sfx) = (tone(220.0, 0.25), tone(1000.0, 0.125));
    let mut music_only = offline_app();
    play_on(&mut music_only, "Music", &music);
    let music_only = render_main(&music_only, FRAMES);
    let mut sfx_only = offline_app();
    play_on(&mut sfx_only, "SFX", &sfx);
    let sfx_only = render_main(&sfx_only, FRAMES);

    let mut app = offline_app();
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>()).output_mode(),
        Some(AudioOutputMode::Manual)
    );
    open(&mut app, &config("radio", "Music", 0.0)).unwrap();
    play_on(&mut app, "Music", &music);
    play_on(&mut app, "SFX", &sfx);
    let main = render_main(&app, FRAMES);
    let radio = read_all(&app, "radio");

    assert!(music_only.iter().any(|sample| sample.abs() > 0.05));
    assert_eq!(radio, music_only, "the secondary carries only its bus");
    for (index, sample) in main.iter().enumerate() {
        let expected = music_only[index] + sfx_only[index];
        assert!((sample - expected).abs() < 1e-5, "main sample {index}");
    }
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert_eq!(audio.secondary_output_format("radio"), None);
    assert_eq!(audio.secondary_output_error("radio"), None);
    assert_eq!(
        audio.secondary_output_status("radio").unwrap(),
        AudioPcmStatus {
            available_frames: 0,
            dropped_frames: 0,
            finished: false,
        }
    );
}

#[test]
fn volume_scales_only_the_secondary_and_ramps_the_same_at_any_block_size() {
    let clip = tone(220.0, 0.25);
    let render = |block: usize| {
        let mut app = offline_app();
        open(&mut app, &config("radio", "Music", -6.0)).unwrap();
        play_on(&mut app, "Music", &clip);
        let mut main = Vec::new();
        let mut radio = Vec::new();
        for segment in 0..2 {
            let mut rendered = 0;
            while rendered < FRAMES * 4 {
                let frames = block.min(FRAMES * 4 - rendered);
                main.extend(render_main(&app, frames));
                radio.extend(read_all(&app, "radio"));
                rendered += frames;
            }
            if segment == 0 {
                AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
                    .set_secondary_output_volume("radio", -20.0)
                    .unwrap();
            }
        }
        (main, radio)
    };
    let (main, radio) = render(64);
    let (other_main, other_radio) = render(37);
    assert_eq!(main, other_main);
    assert_eq!(radio, other_radio);
    assert_eq!(radio.len(), main.len());
    let half = radio.len() / 2;
    let quiet = acacia_audio_mixer::config::db_to_linear(-6.0);
    for (index, sample) in radio[..half].iter().enumerate() {
        assert!((sample - main[index] * quiet).abs() < 1e-5, "sample {index}");
    }
    let ramp = (48_000 / 200) * 2;
    let quieter = acacia_audio_mixer::config::db_to_linear(-20.0);
    for (index, sample) in radio[half + ramp..].iter().enumerate() {
        let expected = main[half + ramp + index] * quieter;
        assert!((sample - expected).abs() < 1e-5, "sample {index}");
    }
    let largest_step = radio
        .windows(3)
        .skip(half - 2)
        .take(ramp)
        .map(|frames| (frames[2] - frames[0]).abs())
        .fold(0.0, f32::max);
    let main_step = main
        .windows(3)
        .map(|frames| (frames[2] - frames[0]).abs())
        .fold(0.0, f32::max);
    assert!(largest_step <= main_step * quiet + 1e-3, "{largest_step}");
}

#[test]
fn device_loss_on_a_secondary_keeps_the_main_running() {
    let clip = tone(220.0, 0.25);
    let mut control = offline_app();
    play_on(&mut control, "Music", &clip);
    let mut app = offline_app();
    open(&mut app, &config("radio", "Music", 0.0)).unwrap();
    open(&mut app, &config("other", "Music", 0.0)).unwrap();
    play_on(&mut app, "Music", &clip);
    assert_eq!(render_main(&app, FRAMES), render_main(&control, FRAMES));

    let shared = Arc::clone(&AudioState::of(&app.world.resource::<Audio>()).lanes.output.secondaries[0].shared);
    acacia_audio_device::state::output::secondary::device::stream_error(
        &shared,
        &cpal::Error::with_message(cpal::ErrorKind::Xrun, "late"),
    );
    app.run_once();
    assert!(
        !AudioState::of(&app.world.resource::<Audio>())
            .secondary_output_status("radio")
            .unwrap()
            .finished
    );

    acacia_audio_device::state::output::secondary::device::stream_error(
        &shared,
        &cpal::Error::with_message(cpal::ErrorKind::BackendError, "device gone"),
    );
    app.run_once();
    control.run_once();

    assert_eq!(render_main(&app, FRAMES), render_main(&control, FRAMES));
    {
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        assert_eq!(audio.output_error(), None);
        assert!(audio.secondary_output_status("radio").unwrap().finished);
        assert!(audio.secondary_output_error("radio").unwrap().contains("device gone"));
        assert!(matches!(
            audio.lanes.output.secondaries[0].sink,
            acacia_audio_device::state::output::secondary::Sink::Stopped
        ));
    }
    assert_eq!(read_all(&app, "radio"), Vec::<f32>::new());
    assert!(!read_all(&app, "other").is_empty());

    // The stopped tap gives its slot back, and the name opens again.
    {
        let mut audio = app.world.resource_mut::<Audio>();
        let audio = AudioState::of_mut(&mut audio);
        assert!(audio.close_secondary_output("radio"));
        assert!(!audio.close_secondary_output("radio"));
    }
    open(&mut app, &config("radio", "Music", 0.0)).unwrap();
    assert_eq!(render_main(&app, FRAMES), render_main(&control, FRAMES));
    assert_eq!(read_all(&app, "radio").len(), FRAMES * 2);
}

#[test]
fn a_device_that_cannot_open_is_refused_by_name_and_leaves_the_main_running() {
    let clip = tone(220.0, 0.25);
    let mut control = offline_app();
    play_on(&mut control, "Music", &clip);
    let mut app = offline_app();
    play_on(&mut app, "Music", &clip);
    let backend = AudioBackend::ALL
        .iter()
        .copied()
        .find(|backend| acacia_audio_mixer::engine::backend_host_id(*backend).is_none())
        .unwrap();
    let error = open_as(
        &mut app,
        &SecondaryOutputConfig {
            backend: Some(backend),
            ..config("radio", "Music", 0.0)
        },
        SinkKind::Device,
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("radio"), "{error}");
    {
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        assert_eq!(audio.secondary_output_names().count(), 0);
        assert_eq!(audio.output_error(), None);
    }
    assert_eq!(render_main(&app, FRAMES), render_main(&control, FRAMES));
    app.run_once();
    assert_eq!(render_main(&app, FRAMES), render_main(&control, FRAMES));
}

#[test]
fn opening_refuses_a_bad_config_before_it_touches_the_bus() {
    let mut app = offline_app();
    open(&mut app, &config("radio", "Music", 0.0)).unwrap();
    for (bad, name) in [
        (config("radio", "SFX", 0.0), "name"),
        (config("late", "Nowhere", 0.0), "bus"),
    ] {
        assert!(matches!(
            open(&mut app, &bad),
            Err(AudioError::InvalidParameter { name: found, .. }) if found == name
        ));
    }
    assert!(open(&mut app, &config("", "Music", 0.0)).is_err());
    assert!(open(&mut app, &config("nan", "Music", f32::NAN)).is_err());
    let mut audio = app.world.resource_mut::<Audio>();
    let audio = AudioState::of_mut(&mut audio);
    assert!(audio.set_secondary_output_volume("radio", f32::NAN).is_err());
    assert!(audio.set_secondary_output_volume("gone", 0.0).is_err());
    assert_eq!(audio.secondary_output_names().collect::<Vec<_>>(), ["radio"]);
    assert_eq!(audio.secondary_output_status("gone"), None);
    assert!(audio.read_secondary_output("gone", &mut [0.0; 2]).is_err());
    assert!(audio.read_secondary_output("radio", &mut [0.0; 3]).is_err());
}

/// A renderer that feeds a device the way a stream callback does.
fn device_renderer(app: &mut App, channels: u16) -> (SecondaryRenderer, Arc<SecondaryShared>) {
    let (format, layout, memory) = {
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        (audio.mix_format().unwrap(), audio.mix_layout().unwrap(), audio.memory())
    };
    let mut mixer = app.world.resource_mut::<AudioMixer>();
    let mixer = &mut *mixer;
    let subscription = mixer
        .subscribe_pcm(
            mixer.find_bus("Music").unwrap(),
            AudioPcmOptions {
                capacity_frames: CAPACITY_FRAMES,
            },
        )
        .unwrap();
    let shared = Arc::new(SecondaryShared::new(0.0));
    let mut renderer = SecondaryRenderer::new(subscription, Arc::clone(&shared), format);
    renderer.convert_to(&layout, channels, &memory).unwrap();
    (renderer, shared)
}

#[test]
fn a_device_stream_primes_converts_channels_and_counts_underruns_without_allocating() {
    let clip = tone(220.0, 0.25);
    let mut app = offline_app();
    play_on(&mut app, "Music", &clip);
    let (mut renderer, shared) = device_renderer(&mut app, 1);
    let mut mono = vec![1.0; FRAMES];
    let main = render_main(&app, 512);
    let operations = measure_memory_operations(|| {
        assert_eq!(renderer.render(&mut mono), 0);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(mono.iter().all(|sample| *sample == 0.0), "still priming");

    let main = [main, render_main(&app, 1024)].concat();
    let operations = measure_memory_operations(|| {
        assert_eq!(renderer.render(&mut mono), 0);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let matrix = AudioChannelMixMatrix::for_layouts(
        &AudioSpeakerLayout::stereo(),
        &AudioSpeakerLayout::for_channels(1).unwrap(),
    );
    let mut expected = vec![0.0; FRAMES];
    matrix.process(&main[..FRAMES * 2], &mut expected).unwrap();
    assert_eq!(mono, expected);
    assert_eq!(shared.written(), FRAMES as u64);

    let mut rest = vec![1.0; 2000];
    let missing = renderer.render(&mut rest);
    assert_eq!(missing, 2000 - (1536 - FRAMES));
    assert_eq!(shared.underruns(), missing as u64);
    assert!(rest[2000 - missing..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_full_tap_counts_dropped_frames_and_never_slows_the_main() {
    let clip = tone(220.0, 0.25);
    let mut control = offline_app();
    play_on(&mut control, "Music", &clip);
    let mut app = offline_app();
    open(&mut app, &config("radio", "Music", 0.0)).unwrap();
    play_on(&mut app, "Music", &clip);
    let frames = CAPACITY_FRAMES as usize + 512;
    let block = 1024;
    for _ in 0..frames / block + 1 {
        assert_eq!(render_main(&app, block), render_main(&control, block));
    }
    let status = AudioState::of(&app.world.resource::<Audio>())
        .secondary_output_status("radio")
        .unwrap();
    assert_eq!(status.available_frames, CAPACITY_FRAMES as usize);
    assert!(status.dropped_frames > 0);
}

#[test]
fn rendering_and_reading_with_a_secondary_open_allocates_nothing() {
    let clip = tone(220.0, 0.25);
    let mut app = offline_app();
    open(&mut app, &config("radio", "Music", -3.0)).unwrap();
    play_on(&mut app, "Music", &clip);
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let mut main = vec![0.0; FRAMES * 2];
    let mut radio = vec![0.0; FRAMES * 2];
    audio.render_into(&mut main).unwrap();
    audio.read_secondary_output("radio", &mut radio).unwrap();
    let operations = measure_memory_operations(|| {
        audio.render_into(&mut main).unwrap();
        assert_eq!(audio.read_secondary_output("radio", &mut radio).unwrap(), FRAMES);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

#[test]
fn inspection_and_live_edits_reach_a_secondary_output() {
    fn apply(app: &mut App, edit: &str) -> Result<(), AudioError> {
        let edit: AudioLiveEdit = serde_json::from_str(&format!(r#"{{"operation":"output","edit":{edit}}}"#)).unwrap();
        let resources = app.world.resources();
        let mut audio_audio = resources.borrow_mut::<Audio>().unwrap();
        let audio = AudioState::of_mut(&mut audio_audio);
        let mut mixer = resources.borrow_mut::<AudioMixer>().unwrap();
        edit.apply(&mut AudioLiveContext {
            audio,
            mixer: &mut mixer,
            events: None,
            beat: None,
            input: None,
            processors: None,
            capture: None,
        })
        .map(|_| ())
    }
    fn inspect(app: &App) -> AudioInspection {
        AudioInspection::capture(
            AudioState::of(&app.world.resource::<Audio>()),
            &app.world.resource::<AudioMixer>(),
            None,
            None,
        )
    }
    let mut app = offline_app();
    assert!(inspect(&app).output.is_none());
    apply(
        &mut app,
        r#"{"operation":"open_secondary","config":{"name":"radio","bus":"Music","volume_db":-6.0}}"#,
    )
    .unwrap();
    apply(
        &mut app,
        r#"{"operation":"secondary_volume","name":"radio","volume_db":-9.0}"#,
    )
    .unwrap();
    let inspection = inspect(&app);
    let output = inspection.output.unwrap();
    let radio = &output.secondaries[0];
    assert_eq!(radio.name, "radio");
    assert_eq!(radio.bus, app.world.resource::<AudioMixer>().find_bus("Music").unwrap());
    assert_eq!(radio.volume_db, -9.0);
    assert!(!radio.finished);
    assert_eq!(radio.error, None);
    apply(&mut app, r#"{"operation":"close_secondary","name":"radio"}"#).unwrap();
    assert!(inspect(&app).output.is_none());
    assert!(apply(&mut app, r#"{"operation":"close_secondary","name":"radio"}"#).is_err());
}

use acacia_audio_device::state::output::secondary::renderer::SecondaryRenderer;
use acacia_audio_device::state::output::secondary::renderer::SecondaryShared;
use std::sync::Arc;
