use crate::effects::*;

fn effect(kind: AudioEffectKind, rate: u32) -> Box<dyn AudioEffectProcessor> {
    match kind {
        AudioEffectKind::Delay => Box::new(Delay::new(1, rate, &acacia_audio_core::AudioMemory::default()).unwrap()),
        AudioEffectKind::Reverb => Box::new(Reverb::new(1, rate, &acacia_audio_core::AudioMemory::default()).unwrap()),
        AudioEffectKind::Chorus => Box::new(Chorus::new(1, rate, &acacia_audio_core::AudioMemory::default()).unwrap()),
        AudioEffectKind::Flanger => {
            Box::new(Flanger::new(1, rate, &acacia_audio_core::AudioMemory::default()).unwrap())
        }
        AudioEffectKind::Phaser => Box::new(Phaser::new(rate)),
        AudioEffectKind::Limiter => {
            Box::new(Limiter::new(1, rate, &acacia_audio_core::AudioMemory::default()).unwrap())
        }
        AudioEffectKind::Bitcrusher => Box::new(Bitcrusher::new()),
        _ => unreachable!(),
    }
}

#[test]
fn parameter_tail_bounds_cover_extrema_without_mutating_audio_state_or_allocating() {
    for rate in [1000, 44_100, 48_000] {
        for kind in [
            AudioEffectKind::Delay,
            AudioEffectKind::Reverb,
            AudioEffectKind::Chorus,
            AudioEffectKind::Flanger,
            AudioEffectKind::Phaser,
            AudioEffectKind::Limiter,
            AudioEffectKind::Bitcrusher,
        ] {
            let mut measured = effect(kind, rate);
            let mut reference = effect(kind, rate);
            let ranges: Vec<_> = measured
                .params()
                .iter()
                .enumerate()
                .map(|(index, param)| AudioEffectParameterRange {
                    index,
                    min: crate::engine::float_bounds(param).unwrap().0,
                    max: crate::engine::float_bounds(param).unwrap().1,
                })
                .collect();
            let mut first = [0.0; 64];
            first[0] = 0.5;
            let mut second = first;
            measured.process(&mut first, 64, 1, rate, None);
            reference.process(&mut second, 64, 1, rate, None);
            let before = measured.tail_samples();
            let mut bound = 0;
            let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                assert_eq!(measured.tail_samples_with_params(&[]), before);
                bound = measured.tail_samples_with_params(&ranges);
            });
            assert_eq!((memory.allocations, memory.deallocations), (0, 0));
            assert!(bound >= before);
            assert_eq!(measured.tail_samples(), before);
            for index in 0..ranges.len() {
                assert_eq!(
                    measured
                        .param(index)
                        .and_then(|value| crate::engine::float_value(&value)),
                    reference
                        .param(index)
                        .and_then(|value| crate::engine::float_value(&value))
                );
            }
            first.fill(0.0);
            second.fill(0.0);
            measured.process(&mut first, 64, 1, rate, None);
            reference.process(&mut second, 64, 1, rate, None);
            assert_eq!(first, second);
            // There are at most five parameters in these effects. Probe each
            // combination of endpoint values to exercise negative feedback too.
            for corner in 0..(1 << ranges.len()) {
                for (index, range) in ranges.iter().enumerate() {
                    measured.set_param(
                        index,
                        (if corner & (1 << index) == 0 {
                            range.min
                        } else {
                            range.max
                        })
                        .into(),
                    );
                }
                assert!(
                    bound >= measured.tail_samples(),
                    "{kind:?} at {rate}: {bound} < {}",
                    measured.tail_samples()
                );
            }
        }
    }
}

#[test]
fn narrow_tail_ranges_reserve_only_the_reachable_delay_and_include_current_values() {
    let mut delay = Delay::new(1, 48_000, &acacia_audio_core::AudioMemory::default()).unwrap();
    delay.set_param(Delay::TIME_MS, (10.0).into());
    delay.set_param(Delay::FEEDBACK, (0.0).into());
    delay.set_param(Delay::MIX, (1.0).into());
    let range = |min, max| AudioEffectParameterRange {
        index: Delay::TIME_MS,
        min,
        max,
    };
    assert_eq!(delay.tail_samples(), 480);
    assert_eq!(delay.tail_samples_with_params(&[range(20.0, 30.0)]), 1440);
    assert_eq!(delay.tail_samples_with_params(&[range(0.0, 5.0)]), 480);
    delay.set_param(Delay::MIX, (0.0).into());
    assert_eq!(delay.tail_samples_with_params(&[range(20.0, 30.0)]), 0);
    assert_eq!(
        delay.tail_samples_with_params(&[
            range(20.0, 30.0),
            AudioEffectParameterRange {
                index: Delay::MIX,
                min: 0.0,
                max: 1.0
            },
        ]),
        1440
    );
}
