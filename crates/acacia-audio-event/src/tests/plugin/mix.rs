use super::*;
use acacia_audio_core::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;

#[test]
fn late_update_takes_a_rewind_request() {
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(crate::plugin::AudioPlugin::without_output());
    let clip = AudioClip::buffered(vec![0.0; 256].into(), 48_000, 1, 256, 256.0 / 48_000.0);
    let mut audio = app.world.resource_mut::<Audio>();
    let audio = AudioState::of_mut(&mut audio);
    let voice = audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    monitor.request_rewind();
    app.run_once();
    assert!(!monitor.take_rewind());
}
