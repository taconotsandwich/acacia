use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn a_same_volume_pitch_change_can_trigger_an_onset() {
    let mut analyzer = OnsetAnalyzer::new(&AudioOnsetOptions::default(), RATE, None).unwrap();
    let pcm: Vec<f32> = (0..RATE * 2)
        .map(|index| {
            let hz = if index < RATE { 1000.0 } else { 3000.0 };
            0.5 * (std::f64::consts::TAU * hz * f64::from(index) / f64::from(RATE)).sin() as f32
        })
        .collect();
    analyzer.analyze(&pcm, 1, RATE, 0);
    let detected = events(&analyzer.shared);
    assert_eq!(detected.len(), 2, "{detected:?}");
    assert!(detected[1].dsp_sample.abs_diff(u64::from(RATE)) <= 512);
}

#[test]
fn a_sustained_tone_does_not_repeat_and_discontinuity_discards_old_events() {
    let mut analyzer = OnsetAnalyzer::new(&AudioOnsetOptions::default(), RATE, None).unwrap();
    let pcm: Vec<f32> = (0..RATE * 2)
        .map(|index| {
            if index < RATE {
                0.5 * (std::f64::consts::TAU * 1000.0 * f64::from(index) / f64::from(RATE)).sin() as f32
            } else {
                0.0
            }
        })
        .collect();
    analyzer.analyze(&pcm, 1, RATE, 7000);
    assert_eq!(
        analyzer.shared.read().unwrap().onset_count,
        1,
        "{:?}",
        events(&analyzer.shared)
    );
    analyzer.analyze(&[0.0], 1, RATE, 100);
    assert_eq!(analyzer.shared.read().unwrap().onset_count, 0);
    assert_eq!(analyzer.shared.read().unwrap().dsp_sample, 100);
    assert!(analyzer.shared.poll().is_none());
}

#[test]
fn onset_readers_get_counters_and_levels_from_one_publication() {
    let (_, receiver) = crossbeam_channel::bounded(1);
    let shared = Arc::new(OnsetShared::new(receiver, None));
    let writer = {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            for index in 1..=100_000 {
                shared.publish(AudioOnsetSnapshot {
                    flux: index as f32,
                    threshold: index as f32,
                    rms: index as f32,
                    sample_rate: index as u32,
                    dsp_sample: index,
                    onset_count: index,
                    last_onset_sample: index,
                    dropped_events: index,
                    ..Default::default()
                });
            }
        })
    };
    loop {
        let finished = writer.is_finished();
        if let Some(snapshot) = shared.read() {
            assert_eq!(snapshot.flux, snapshot.sequence as f32);
            assert_eq!(snapshot.threshold, snapshot.sequence as f32);
            assert_eq!(snapshot.rms, snapshot.sequence as f32);
            assert_eq!(u64::from(snapshot.sample_rate), snapshot.sequence);
            assert_eq!(snapshot.dsp_sample, snapshot.sequence);
            assert_eq!(snapshot.onset_count, snapshot.sequence);
            assert_eq!(snapshot.last_onset_sample, snapshot.sequence);
            assert_eq!(snapshot.dropped_events, snapshot.sequence);
        }
        if finished {
            break;
        }
    }
    writer.join().unwrap();
    assert_eq!(shared.read().unwrap().sequence, 100_000);
}

fn events(shared: &OnsetShared) -> Vec<AudioOnsetEvent> {
    std::iter::from_fn(|| shared.poll()).collect()
}

#[test]
fn several_attacks_in_one_callback_are_all_queued_with_their_clocks() {
    let options = AudioOnsetOptions::default();
    let pcm = bursts(0.5);
    let mut analyzer = OnsetAnalyzer::new(&options, RATE, None).unwrap();
    let shared = analyzer.shared();
    assert_eq!(shared.read(), None);
    let operations = measure_memory_operations(|| analyzer.analyze(&pcm, 1, RATE, 1000));
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    let detected = events(&shared);
    assert_eq!(detected.len(), 4, "{detected:?}");
    for (event, expected) in detected.iter().zip([9600, 28800, 48000, 67200]) {
        assert!(
            event.dsp_sample.abs_diff(expected + 1000) <= options.window_size as u64 / 2,
            "{event:?}"
        );
        assert_eq!(event.sample_rate, RATE);
        assert!(event.strength > 0.0);
    }
    let snapshot = shared.read().unwrap();
    assert_eq!(snapshot.sequence, pcm.len() as u64 / options.hop_size as u64);
    assert_eq!(snapshot.onset_count, 4);
    assert_eq!(snapshot.dropped_events, 0);
    assert_eq!(snapshot.last_onset_sample, detected.last().unwrap().dsp_sample);
}

#[test]
fn callback_partitioning_does_not_change_detection() {
    let options = AudioOnsetOptions::default();
    let pcm = bursts(0.5);
    let mut whole = OnsetAnalyzer::new(&options, RATE, None).unwrap();
    let mut split = OnsetAnalyzer::new(&options, RATE, None).unwrap();
    whole.analyze(&pcm, 1, RATE, 0);
    for (index, block) in pcm.chunks(37).enumerate() {
        split.analyze(block, 1, RATE, (index * 37) as u64);
    }
    assert_eq!(whole.shared.read(), split.shared.read());
    assert_eq!(events(&whole.shared), events(&split.shared));
}

#[test]
fn silence_gate_interval_and_overflow_are_observable() {
    let pcm = bursts(0.5);
    let mut quiet = OnsetAnalyzer::new(&AudioOnsetOptions::default(), RATE, None).unwrap();
    quiet.analyze(&bursts(0.00001), 1, RATE, 0);
    assert_eq!(quiet.shared.read().unwrap().onset_count, 0);
    let mut sparse = OnsetAnalyzer::new(
        &AudioOnsetOptions {
            min_interval_ms: 500.0,
            ..Default::default()
        },
        RATE,
        None,
    )
    .unwrap();
    sparse.analyze(&pcm, 1, RATE, 0);
    let sparse_events = events(&sparse.shared);
    assert_eq!(sparse_events.len(), 2);
    assert!(sparse_events[1].dsp_sample - sparse_events[0].dsp_sample >= 24000);
    let mut bounded = OnsetAnalyzer::new(
        &AudioOnsetOptions {
            event_capacity: 1,
            ..Default::default()
        },
        RATE,
        None,
    )
    .unwrap();
    bounded.analyze(&pcm, 1, RATE, 0);
    let snapshot = bounded.shared.read().unwrap();
    assert_eq!(snapshot.onset_count, 4);
    assert_eq!(snapshot.dropped_events, 3);
    assert_eq!(events(&bounded.shared).len(), 1);
    bounded.shared.request_reset();
    let operations = measure_memory_operations(|| bounded.analyze(&[0.0; 256], 1, RATE, pcm.len() as u64));
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(bounded.shared.read().unwrap().onset_count, 0);
    assert_eq!(bounded.shared.read().unwrap().dropped_events, 0);
    assert!(bounded.shared.poll().is_none());
}

#[test]
fn invalid_options_do_not_prepare_unbounded_work() {
    for options in [
        AudioOnsetOptions {
            window_size: 1000,
            ..Default::default()
        },
        AudioOnsetOptions {
            hop_size: 0,
            ..Default::default()
        },
        AudioOnsetOptions {
            sensitivity: f32::NAN,
            ..Default::default()
        },
        AudioOnsetOptions {
            history_ms: 0.0,
            ..Default::default()
        },
        AudioOnsetOptions {
            history_ms: 10000.0,
            hop_size: 1,
            ..Default::default()
        },
        AudioOnsetOptions {
            min_interval_ms: -1.0,
            ..Default::default()
        },
        AudioOnsetOptions {
            silence_db: f32::INFINITY,
            ..Default::default()
        },
        AudioOnsetOptions {
            event_capacity: 0,
            ..Default::default()
        },
        AudioOnsetOptions {
            event_capacity: 4097,
            ..Default::default()
        },
    ] {
        assert!(OnsetAnalyzer::new(&options, RATE, None).is_err());
    }
}

#[test]
fn flux_is_the_mean_rise_of_the_magnitudes_above_dc() {
    let options = AudioOnsetOptions::default();
    let mut analyzer = OnsetAnalyzer::new(&options, RATE, None).unwrap();
    let pcm: Vec<f32> = (0..options.hop_size)
        .map(|index| 0.5 * (index as f32 * 0.3).sin())
        .collect();
    analyzer.analyze(&pcm, 1, RATE, 0);
    // The first analysis rises from silence, so every magnitude is its rise.
    let mut spectrum = crate::AudioSpectrumSnapshot::default();
    assert!(analyzer.spectrum.shared().read_into(&mut spectrum));
    let rise: f64 = spectrum.magnitudes[1..].iter().map(|value| f64::from(*value)).sum();
    let expected = (rise / (spectrum.magnitudes.len() - 1) as f64) as f32;
    assert!(expected > 0.0);
    assert_eq!(analyzer.shared.read().unwrap().flux, expected);
}

#[path = "onset_support.rs"]
mod support;
use support::{RATE, bursts};

#[path = "onset_memory.rs"]
mod memory;
