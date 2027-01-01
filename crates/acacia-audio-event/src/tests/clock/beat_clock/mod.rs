use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_clock::BeatClock;
#[cfg(test)]
use acacia_audio_clock::DspClock;
use acacia_audio_clock::clock::beat_clock::floor_sample;
use acacia_audio_clock::{TempoMap, TempoSegment};

use proptest::prelude::*;
use std::sync::Arc;

use acacia_app::App;
use acacia_loader::AssetLoaderPlugin;

fn clock_with_map(tempo_map: TempoMap) -> BeatClock {
    BeatClock::with_tempo_map(Arc::new(DspClock::new(48_000)), tempo_map)
}

fn tempo_map_strategy() -> impl Strategy<Value = TempoMap> {
    prop::collection::vec((20u16..=300, 1u8..=64), 1..=6).prop_map(|entries| {
        let mut start_beat = 0.0;
        let segments = entries
            .into_iter()
            .map(|(bpm, length)| {
                let segment = TempoSegment::new(start_beat, f64::from(bpm));
                start_beat += f64::from(length);
                segment
            })
            .collect();
        TempoMap::from_segments(segments)
    })
}

#[test]
fn starts_at_the_creation_sample_with_default_meter() {
    let dsp_clock = Arc::new(DspClock::new(48_000));
    dsp_clock.advance(1_234);
    let clock = BeatClock::new(Arc::clone(&dsp_clock));

    assert_eq!(clock.origin_sample(), 1_234);
    assert_eq!(clock.sample_rate(), 48_000);
    assert_eq!(clock.bpm(), 120.0);
    assert_eq!(clock.signature(), (4, 4));
    assert_eq!(clock.beat(), 0.0);
    assert_eq!(clock.bar(), 1);
    assert_eq!(clock.beat_in_bar(), 0);
}

#[test]
fn set_bpm_keeps_the_current_beat_continuous() {
    let dsp_clock = Arc::new(DspClock::new(48_000));
    let mut clock = BeatClock::new(Arc::clone(&dsp_clock));
    dsp_clock.advance(30_000);
    let before = clock.beat();

    clock.set_bpm(60.0).unwrap();

    assert!((clock.beat() - before).abs() < 1e-12);
    assert_eq!(clock.sample_for_beat(before + 1.0), 78_000);
    dsp_clock.advance(48_000);
    assert!((clock.beat() - (before + 1.0)).abs() < 1e-12);
    assert_eq!(clock.bpm(), 60.0);
}

#[test]
fn seven_eight_uses_seven_tempo_beats_per_bar() {
    let dsp_clock = Arc::new(DspClock::new(48_000));
    let mut clock = BeatClock::new(Arc::clone(&dsp_clock));
    clock.set_bpm(140.0).unwrap();
    clock.set_signature(7, 8);

    assert_eq!(clock.signature(), (7, 8));
    assert_eq!(clock.sample_for_beat(7.0), 144_000);
    dsp_clock.advance(144_000);
    assert_eq!(clock.bar(), 2);
    assert_eq!(clock.beat_in_bar(), 0);
}

#[test]
fn audio_plugin_registers_a_beat_clock_using_the_audio_clock() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(crate::AudioPlugin::without_output());

    let dsp_clock = Arc::clone(&app.world.resource::<acacia_audio_clock::AudioClock>().dsp());
    dsp_clock.advance(24_000);

    let beat_clock = app.world.resource::<BeatClock>();
    assert_eq!(beat_clock.beat(), 1.0);
    assert_eq!(beat_clock.bpm(), 120.0);
    assert_eq!(beat_clock.signature(), (4, 4));
}

#[test]
fn reinstalling_the_plugin_preserves_the_existing_beat_clock() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(crate::AudioPlugin::without_output());
    app.world.resource_mut::<BeatClock>().set_bpm(90.0).unwrap();

    app.add_plugin(crate::AudioPlugin::without_output());

    assert_eq!(app.world.resource::<BeatClock>().bpm(), 90.0);
}

#[test]
fn reinstalling_after_the_audio_clock_changes_rebuilds_the_beat_clock() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(crate::AudioPlugin::without_output());
    app.world.resource_mut::<BeatClock>().set_bpm(90.0).unwrap();

    let replacement = Arc::new(DspClock::new(44_100));
    replacement.advance(123);
    *app.world.resource_mut::<acacia_audio_clock::AudioClock>() =
        acacia_audio_clock::AudioClock::from_dsp(Arc::clone(&replacement));
    app.add_plugin(crate::AudioPlugin::without_output());

    let beat_clock = app.world.resource::<BeatClock>();
    assert_eq!(beat_clock.origin_sample(), 123);
    assert_eq!(beat_clock.sample_rate(), 44_100);
    assert_eq!(beat_clock.bpm(), 120.0);
    assert_eq!(beat_clock.signature(), (4, 4));
}

#[test]
fn sample_conversion_floors_a_value_just_below_an_integer() {
    let just_below = f64::from_bits(1_000.0f64.to_bits() - 1);
    assert_eq!(floor_sample(just_below), 999);
}

proptest! {
    #[test]
    fn sample_derived_beats_round_trip_segment_by_segment(
        tempo_map in tempo_map_strategy(),
        sample in 0u64..60_000_000,
    ) {
        let clock = clock_with_map(tempo_map);
        let beat = clock.beat_for_sample(sample);
        let mapped_sample = clock.sample_for_beat(beat);
        let mapped_beat = clock.beat_for_sample(mapped_sample);

        prop_assert_eq!(mapped_sample, sample);
        prop_assert!((mapped_beat - beat).abs() < 1e-9);
    }

    #[test]
    fn whole_beat_samples_are_strictly_increasing(
        tempo_map in tempo_map_strategy(),
        beat in 0u16..512,
    ) {
        let clock = clock_with_map(tempo_map);
        let beat = f64::from(beat);
        let sample = clock.sample_for_beat(beat);
        prop_assert!(clock.sample_for_beat(beat + 1.0) > sample);
        prop_assert!((clock.beat_for_sample(sample) - beat).abs() < 1e-9);
    }

    #[test]
    fn tempo_segment_boundaries_are_exact_inverses(tempo_map in tempo_map_strategy()) {
        let clock = clock_with_map(tempo_map);
        for segment in clock.tempo_map().segments() {
            let mapped = clock.beat_for_sample(clock.sample_for_beat(segment.start_beat));
            prop_assert!((mapped - segment.start_beat).abs() < 1e-9);
        }
    }

    #[test]
    fn fractional_beats_lose_at_most_one_sample_of_precision(
        tempo_map in tempo_map_strategy(),
        whole in 0u16..512,
        fraction in 0u8..64,
    ) {
        let clock = clock_with_map(tempo_map);
        let beat = f64::from(whole) + f64::from(fraction) / 64.0;
        let sample = clock.sample_for_beat(beat);
        let mapped = clock.beat_for_sample(sample);

        prop_assert!((mapped - beat).abs() <= 300.0 / (48_000.0 * 60.0) + 1e-12);
        prop_assert!(clock.sample_for_beat(beat + 1.0 / 64.0) > sample);
    }
}
