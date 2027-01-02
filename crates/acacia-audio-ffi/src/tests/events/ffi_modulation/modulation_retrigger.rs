use super::*;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::modulation::ModulatorAction;

#[test]
fn modulator_ffi_controls_preserve_identity_and_queue_order() {
    let (mut world, receiver) = super::super::support::audio_world_with_queue_capacity(1);
    let clip = AudioClip::buffered(Arc::from([1.0; 128]), 48_000, 1, 128, 128.0 / 48_000.0);
    let voice = AudioState::of_mut(&mut world.resource_mut::<Audio>())
        .play(&clip, &AudioPlayOptions::default())
        .unwrap();
    receiver.recv().unwrap();
    let input = FfiAudioModulator {
        attack: 0.01,
        sustain: 1.0,
        release: 0.01,
        ..modulator(2)
    };
    enter_world(&mut world, |_| {
        let (status, installed) = set(voice.raw(), Some(&input));
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(acacia_audio_modulator_restart(Some(&installed)), StatusCode::Ok);
        assert_ne!(acacia_audio_modulator_release(Some(&installed)), StatusCode::Ok);
        assert!(matches!(receiver.recv().unwrap(), AudioCommand::SetVoicePreset { .. }));
        assert_eq!(acacia_audio_modulator_release(Some(&installed)), StatusCode::Ok);
        assert!(matches!(
            receiver.recv().unwrap(),
            AudioCommand::ControlVoiceModulator {
                action: ModulatorAction::Release,
                ..
            }
        ));
        assert_eq!(acacia_audio_modulator_restart(Some(&installed)), StatusCode::Ok);
        assert!(matches!(
            receiver.recv().unwrap(),
            AudioCommand::ControlVoiceModulator {
                action: ModulatorAction::Restart { release: false },
                ..
            }
        ));
        assert_eq!(handle(voice.raw()).map(|current| current.id), Ok(installed.id));
        let random = FfiAudioModulator {
            min: 0.5,
            max: 0.5,
            ..modulator(3)
        };
        let (status, current) = set(voice.raw(), Some(&random));
        assert_eq!(status, StatusCode::Ok);
        receiver.recv().unwrap();
        assert_eq!(
            acacia_audio_modulator_release(Some(&current)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_modulator_restart(Some(&installed)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_modulator_release(Some(&installed)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_modulator_restart(None), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "handle: null pointer");
        assert_eq!(acacia_audio_modulator_release(None), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "handle: null pointer");
        assert!(receiver.is_empty());
    })
    .expect("no world is bound");
}
