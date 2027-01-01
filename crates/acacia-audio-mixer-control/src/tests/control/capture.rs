//! Bus captures: starting one creates the file and installs its tap,
//! stopping closes the file and removes the tap, and a refused start leaves
//! neither a file nor a running capture behind.

use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_analysis::AudioAnalyzer;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_source_graph::MixerHost;
use std::path::PathBuf;

const RATE: u32 = 48_000;

fn controls(capacity: usize) -> (AudioMixer<MixerHost>, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        sample_rate: RATE,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(capacity);
    let fixture = MixerFixture::new(sender, &config);
    (AudioMixer::new(fixture.parts(), &config).unwrap(), receiver)
}

fn take_tap(receiver: &crossbeam_channel::Receiver<AudioCommand>) -> Option<Box<dyn AudioAnalyzer>> {
    match receiver.try_recv().expect("a capture tap command") {
        AudioCommand::SetBusAnalyzer { bus, slot, analyzer } => {
            assert_eq!((bus, slot), (AudioBusId::MASTER, CAPTURE_SLOT));
            analyzer
        }
        other => panic!("unexpected {other:?}"),
    }
}

/// A file of its own for `name`, gone after the test.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let file = format!("acacia-mixer-control-capture-{}-{name}.wav", std::process::id());
        Self(std::env::temp_dir().join(file))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn a_capture_writes_its_file_until_it_is_stopped() {
    let (mut mixer, receiver) = controls(8);
    let file = Scratch::new("start-stop");
    assert!(!mixer.capture_running(AudioBusId::MASTER));
    assert!(mixer.capture_status(AudioBusId::MASTER).is_none());
    mixer
        .start_capture(AudioBusId::MASTER, &file.0, &AudioCaptureOptions::default())
        .unwrap();
    assert!(file.0.exists());
    assert!(mixer.capture_running(AudioBusId::MASTER));
    assert!(!mixer.capture_status(AudioBusId::MASTER).unwrap().finished);
    let mut tap = take_tap(&receiver).expect("a tap to install");
    tap.analyze(&[0.25, -0.25, 0.5, -0.5], 2, RATE, 0);
    let status = mixer
        .stop_capture(AudioBusId::MASTER)
        .unwrap()
        .expect("the running capture");
    assert_eq!(status.frames, 2);
    assert!(status.finished);
    assert!(status.error.is_none(), "{status:?}");
    assert!(take_tap(&receiver).is_none());
    assert!(!mixer.capture_running(AudioBusId::MASTER));
    assert!(mixer.stop_capture(AudioBusId::MASTER).unwrap().is_none());
    assert!(receiver.is_empty());
}

#[test]
fn a_refused_capture_leaves_no_file_and_no_running_capture() {
    let (mut mixer, receiver) = controls(1);
    let file = Scratch::new("refused");
    assert!(matches!(
        mixer.start_capture(AudioBusId::from_raw(9), &file.0, &AudioCaptureOptions::default()),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(!file.0.exists());
    mixer.set_bus_muted(AudioBusId::MASTER, true).unwrap();
    assert!(matches!(
        mixer.start_capture(AudioBusId::MASTER, &file.0, &AudioCaptureOptions::default()),
        Err(AudioError::CommandQueueFull)
    ));
    assert!(!file.0.exists());
    assert!(!mixer.capture_running(AudioBusId::MASTER));
    assert!(matches!(receiver.try_recv(), Ok(AudioCommand::SetBusMute { .. })));
    assert!(receiver.is_empty());
}
