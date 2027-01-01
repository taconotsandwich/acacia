//! A game's settings load before its output opens, so the rows of its file first
//! open on a mix the next build of the plugin replaces.

use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_mixer::state::options::AudioPlayOptions;

const FRAMES: usize = 64 * BLOCK;

/// A loaded file, then the build after it.
fn booted() -> Mix {
    let mut mix = Mix::of(mixer(None, None));
    mix.apply(with_rows(
        vec![output("Monitor", "Music", 0.0)],
        vec![objects(2)],
        vec![haptic(3)],
    ));
    mix.app.add_plugin(AudioPlugin::without_output());
    mix
}

#[test]
fn a_build_after_the_file_loaded_runs_its_rows_on_the_mix_it_brings_up() {
    let mut mix = booted();
    assert_eq!(mix.outputs(), ["Monitor"]);
    assert_eq!(mix.objects(), Some(2));
    assert_eq!(mix.haptic_device(), Some(3));

    let bus = mix.app.world.resource::<AudioMixer>().find_bus("Music").unwrap();
    let clip = AudioClip::buffered(
        vec![0.5; FRAMES].into(),
        48_000,
        1,
        FRAMES as u64,
        FRAMES as f64 / 48_000.0,
    );
    let mut audio = mix.app.world.resource_mut::<Audio>();
    let state = AudioState::of_mut(&mut audio);
    let options = AudioPlayOptions {
        bus,
        looping: true,
        ..Default::default()
    };
    state.play(&clip, &options).unwrap();
    let state_audio = mix.app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    state.render(FRAMES).unwrap();

    let mut monitor = vec![0.0; FRAMES];
    let read = state.read_secondary_output("Monitor", &mut monitor).unwrap();
    assert!(read > 0, "the output on the new mix hears nothing");
    assert_near(monitor[read - 1], 0.5, "the output on the new mix");

    // The envelope a haptic row moves its device by.
    let mixer = mix.app.world.resource::<AudioMixer>();
    let measured = mixer.envelope(bus).expect("the new mix measures the bus");
    assert_near(measured.level, 0.5, "the envelope on the new mix");
}
