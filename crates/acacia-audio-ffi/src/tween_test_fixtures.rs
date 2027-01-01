//! Headless fixtures for the managed bridge integration suite.
use acacia_audio::{AudioClip, AudioCommand, AudioMixerSettings, AudioPlayOptions, engine::AudioState};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_scripting_core::ffi::access::write_world;

struct AudioTransport {
    _receiver: crossbeam_channel::Receiver<AudioCommand>,
}
impl acacia_ecs::Resource for AudioTransport {}

/// Replace the audio state with a headless transport and return voice ID + 1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_audio_voice() -> u64 {
    acacia_ffi_abi::guard(|| {
        write_world(|world| {
            let (sender, receiver) = crossbeam_channel::bounded(4096);
            let mut state = AudioState::new(sender, &AudioMixerSettings::default());
            let clip = AudioClip::buffered(vec![0.; 64].into(), 48_000, 1, 64, 64. / 48_000.);
            let voice = state.play(&clip, &AudioPlayOptions::default()).expect("fixture voice");
            world.insert_resource(state.into_audio());
            world.insert_resource(AudioTransport { _receiver: receiver });
            u64::from(voice.raw()) + 1
        })
        .unwrap_or(0)
    })
}
