use crate::AudioPlugin;
use acacia_app::App;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioBusId, AudioClip};
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_mixer::mixer::capture::AudioCaptureOptions;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer::{config::AudioBusConfig, config::AudioMixerSettings};
use acacia_audio_pcm::AudioCaptureFormat;
use acacia_loader::AssetLoaderPlugin;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const RATE: u32 = 48_000;
const BLOCK: usize = 512;

#[test]
fn manual_render_captures_every_sample_through_a_ring_smaller_than_one_block() {
    let file = Scratch::new("manual-ring");
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(config());
    app.add_plugin(AudioPlugin::without_output());
    app.world
        .resource_mut::<AudioMixer>()
        .start_capture(
            AudioBusId::MASTER,
            &file.0,
            &AudioCaptureOptions {
                buffer_ms: 1,
                ..float_options()
            },
        )
        .unwrap();
    let source = AudioClip::buffered(clip(RATE as usize), RATE, 2, u64::from(RATE), 1.0);
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .play(&source, &AudioPlayOptions::default())
        .unwrap();
    let mut expected = Vec::new();
    for frames in [1, 513, 17, 4096, 8191, 37] {
        expected.extend(AudioState::of(&app.world.resource::<Audio>()).render(frames).unwrap());
    }
    let status = app
        .world
        .resource_mut::<AudioMixer>()
        .stop_capture(AudioBusId::MASTER)
        .unwrap()
        .unwrap();
    assert_eq!(status.frames as usize * 2, expected.len());
    assert_eq!(status.dropped_frames, 0);
    assert!(status.finished && status.error.is_none(), "{status:?}");
    assert!(expected.iter().any(|sample| *sample != 0.0));
    assert_eq!(read_back(&file.0).1, expected);
}

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        sample_rate: RATE,
        buffer_size: BLOCK as u32,
        buses: vec![AudioBusConfig {
            name: "Voice".into(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

/// A file of its own for `name`, gone after the test.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let file = format!("acacia-capture-{}-{name}.wav", std::process::id());
        Self(std::env::temp_dir().join(file))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn float_options() -> AudioCaptureOptions {
    AudioCaptureOptions {
        format: AudioCaptureFormat::Float32,
        ..Default::default()
    }
}

/// A stereo clip: a ramp on the left, its mirror on the right.
fn clip(frames: usize) -> Arc<[f32]> {
    (0..frames)
        .flat_map(|frame| {
            let value = (frame % 100) as f32 / 200.0;
            [value, -value]
        })
        .collect()
}

fn read_back(path: &Path) -> (hound::WavSpec, Vec<f32>) {
    let mut reader = hound::WavReader::open(path).expect("a finished file");
    let spec = reader.spec();
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().map(|sample| sample.unwrap()).collect(),
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .map(|sample| f32::from(sample.unwrap()) / 32_768.0)
            .collect(),
    };
    (spec, samples)
}
