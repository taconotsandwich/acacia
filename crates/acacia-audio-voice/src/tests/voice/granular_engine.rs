use super::*;
use acacia_audio_core::engine::AudioClipInternal;

fn constant_clip() -> AudioClip {
    AudioClip::buffered(vec![1.0; 100].into(), 100, 1, 100, 1.0)
}

#[test]
fn grains_start_at_the_configured_density() {
    let options = AudioGranularOptions {
        grains_per_second: 25.0,
        grain_seconds: 1.0,
        ..Default::default()
    };
    let mut generator = Granulator::new(&constant_clip(), options, &AudioMemory::default()).unwrap();
    let monitor = generator.monitor();
    let mut active = Vec::new();
    for _ in 0..9 {
        generator.sample(100, 1.0);
        generator.publish();
        active.push(monitor.read().active_grains);
    }
    assert_eq!(active, [1, 1, 1, 1, 2, 2, 2, 2, 3]);
}

#[test]
fn pan_spread_places_grains_on_both_sides_at_equal_power() {
    let options = AudioGranularOptions {
        max_grains: 1,
        grains_per_second: 25.0,
        grain_seconds: 0.03,
        pan_spread: 1.0,
        ..Default::default()
    };
    let mut generator = Granulator::new(&constant_clip(), options, &AudioMemory::default()).unwrap();
    let mut sides = [0; 2];
    for _ in 0..32 {
        let block: Vec<[f32; 2]> = (0..4).map(|_| generator.sample(100, 1.0)).collect();
        let [left, right] = block[1];
        assert!((left * left + right * right - 1.0).abs() < 1e-5, "{block:?}");
        sides[usize::from(right > left)] += 1;
    }
    assert!(sides[0] > 0 && sides[1] > 0, "{sides:?}");
}

#[test]
fn the_duration_is_the_clip_length_in_seconds() {
    let clip = AudioClip::buffered(vec![0.0; 146].into(), 24_000, 2, 73, 73.0 / 24_000.0);
    let generator = Granulator::new(&clip, AudioGranularOptions::default(), &AudioMemory::default()).unwrap();
    assert_eq!(generator.duration(), 73.0 / 24_000.0);
}
