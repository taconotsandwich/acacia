//! The audio output and the loaders Play opens for a project with audio on.

use acacia_audio::engine::AudioClockInternal as _;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_editor_play::PlayModeBackend;

use super::{audio_project, output_turn, play};

#[test]
fn play_audio_package_decodes_samples_without_runtime_defaults() {
    let _turn = output_turn();
    let project = audio_project();
    let mut backend = play(project.path());

    // One mono PCM16 frame at 48 kHz. Exercise the loaders installed by Play,
    // without registering a decoder in the test or enabling runtime defaults.
    let wav = b"RIFF\x26\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x80\xbb\x00\x00\x00\x77\x01\x00\x02\x00\x10\x00data\x02\x00\x00\x00\x00\x20";
    {
        let mut server = backend
            .session_world_mut()
            .unwrap()
            .resource_mut::<acacia_loader::AssetServer>();
        let id = AssetId::new();
        let mut catalog = acacia_loader::development::DevelopmentCatalog::new();
        catalog.register(
            id,
            "acacia.audio.audioclip",
            "sample.wav",
            Some("project://assets/sample.wav"),
        );
        server.add_catalog(catalog);
        let clip = server.load_from_bytes::<acacia_audio::AudioClip>(id, wav);
        assert_eq!(
            clip.state(),
            acacia_core::AssetState::Loaded,
            "{:?}",
            acacia_loader::engine::handle_error(&clip)
        );
        assert!(clip.get().is_some());
    }
    backend.exit().unwrap();
}

#[test]
fn play_audio_package_advances_dsp_time_across_steps() {
    let _turn = output_turn();
    let project = audio_project();
    let mut backend = play(project.path());
    let clock = Arc::clone(
        &backend
            .session_world()
            .unwrap()
            .resource::<acacia_audio::AudioClock>()
            .dsp(),
    );
    let started = clock.current_samples();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while clock.current_samples() == started && std::time::Instant::now() < deadline {
        backend.step(1).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let advanced = clock.current_samples();
    backend.exit().unwrap();
    assert!(
        advanced > started,
        "Play must drive the project's audio output: DSP time stayed at {started} samples"
    );
}
