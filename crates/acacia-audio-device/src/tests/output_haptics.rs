use super::HapticMotors;
use crate::{AudioMixer, AudioState};
use acacia_audio_analysis::AudioEnvelopeOptions;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

#[derive(Default)]
struct Motors {
    stopped: Vec<u32>,
}

impl HapticMotors for Motors {
    fn set_haptics(&mut self, device: u32, _low: f32, _high: f32, _lease_seconds: f32) {
        panic!("a silent mix moved device {device}");
    }

    fn stop_haptics(&mut self, device: u32) {
        self.stopped.push(device);
    }
}

#[test]
fn a_haptic_row_reports_its_device_and_gains_until_its_bus_stops_driving() {
    let config = AudioMixerSettings::default();
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(sender, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    audio
        .start_haptic_bus(&mut mixer, "SFX", 7, 0.5, 2.0, &AudioEnvelopeOptions::default())
        .unwrap();

    assert_eq!(audio.haptic_bus("SFX"), Some((7, 0.0, 0.5, 2.0)));
    assert_eq!(audio.haptic_bus("Music"), None);
    assert!(!audio.stop_haptic_bus(&mut mixer, "Music").unwrap());
    assert_eq!(audio.haptic_bus("SFX"), Some((7, 0.0, 0.5, 2.0)));

    assert!(audio.stop_haptic_bus(&mut mixer, "SFX").unwrap());
    assert_eq!(audio.haptic_bus("SFX"), None);
    let mut motors = Motors::default();
    audio.drive_haptics(&mixer, &mut motors);
    assert_eq!(motors.stopped, [7]);
}
