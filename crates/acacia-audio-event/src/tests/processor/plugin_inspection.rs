use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_benchmark_support::AudioPluginFixture;

#[test]
fn inspection_of_loaded_plugin_does_not_retain_library_leases() {
    let fixture = AudioPluginFixture::new(0);
    let config = AudioMixerSettings::default();
    let (sender, _receiver) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(sender, &config);
    let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let processors = audio.processors().unwrap().clone();
    let mut registry = processors.lock();
    // SAFETY: this test fixture follows the processor SDK contract.
    let plugin = unsafe { registry.load_plugin(&mut audio, &fixture.path) }.unwrap();
    drop(registry);
    let snapshot = crate::AudioInspection::capture(&audio, &mixer, None, None).with_processors(Some(&processors));
    let inspected = snapshot.processors.as_ref().unwrap();
    assert_eq!(inspected.plugins[0].id, plugin);
    assert_eq!(inspected.plugins[0].name, "fixture");
    assert_eq!(inspected.plugins[0].processors.len(), 2);
    assert_eq!(inspected.factories.len(), 2);
    assert!(inspected.factories.iter().all(|factory| factory.live_instances == 0));
    processors.lock().unload_plugin(&mut audio, plugin).unwrap();
    assert_eq!(fixture.counts(), [[0, 0, 2, 2]]);
    assert_eq!(
        inspected.plugins[0].path,
        fixture.path.canonicalize().unwrap().to_string_lossy()
    );
    if let Ok(directory) = std::env::var("ACACIA_UPDATE_AUDIO_INSPECTION_FIXTURES") {
        std::fs::write(
            std::path::Path::new(&directory).join("audio-inspection-plugins.json"),
            snapshot.to_json().unwrap(),
        )
        .unwrap();
    }
}
