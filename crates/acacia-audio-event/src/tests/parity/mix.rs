//! The mix the way a Wwise project sets one up: an HDR window on a bus, the
//! loud events moving it and every event under it following.

use super::*;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::schema::hdr::AudioHdrConfig;
use acacia_audio_mixer::schema::hdr::AudioHdrReleaseMode;

/// A full-volume event sits 12 dB over this window, so it lowers the bus 9 dB.
fn window() -> AudioHdrConfig {
    AudioHdrConfig::default()
        .with_threshold_db(-12.0)
        .with_ratio(4.0)
        .with_attack_seconds(0.0)
        .with_release_seconds(0.05)
        .with_release_mode(AudioHdrReleaseMode::Exponential)
}

/// The default project with the HDR window on its SFX bus.
fn project() -> AudioMixerSettings {
    let mut config = AudioMixerSettings::default();
    let sfx = config
        .buses
        .iter_mut()
        .find(|bus| bus.name == "SFX")
        .expect("an SFX bus");
    sfx.hdr = Some(window());
    config
}

/// An event on the SFX bus playing a 0.5 tone at `volume`, which is the level
/// the window reads for it.
fn on_sfx(h: &mut Harness, path: &str, volume: f32) -> Arc<AudioEventDefinition> {
    tone(h, path, 0.5);
    let layer = EventLayer {
        clip: path.into(),
        volume,
        ..Default::default()
    };
    let mut data = named(path, Instrument::Layered { layers: vec![layer] });
    data.bus = "SFX".into();
    Arc::new(data)
}

fn decibels(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

fn tail(output: &[f32]) -> &[f32] {
    &output[output.len() - 512..]
}

#[test]
fn an_hdr_window_lowers_the_quiet_ambience_under_an_explosion_and_lets_it_back() {
    let mut h = Harness::with_config(project(), 256);
    // Wind at -12 dB sits at the top of the window and moves nothing.
    let wind = on_sfx(&mut h, "wind", 0.25);
    begin(&mut h, wind);
    frame(&mut h);
    let calm = gain(0.5 * 0.25);
    level(tail(&play(&mut h, 4_800, 256)), calm);

    // An explosion at full volume moves the window up 12 dB over the
    // threshold, and the ratio of 4 lowers the whole bus by 9 dB.
    let blast = on_sfx(&mut h, "blast", 1.0);
    let blast = begin(&mut h, blast);
    frame(&mut h);
    let loud = (calm + gain(0.5)) * decibels(-9.0);
    level(tail(&play(&mut h, 4_800, 256)), loud);

    // Once the explosion ends, the window falls back on its release and the
    // wind returns to its own level.
    h.events.stop(blast, AudioFade::IMMEDIATE).unwrap();
    frame(&mut h);
    play(&mut h, 240, 240);
    let after = play(&mut h, 24_000, 256);
    let first = after[0];
    assert!(first < calm - 1e-3, "{first} is still under the window");
    assert!(first > calm * decibels(-9.0) - 1e-5, "{first}");
    level(tail(&after), calm);
}
