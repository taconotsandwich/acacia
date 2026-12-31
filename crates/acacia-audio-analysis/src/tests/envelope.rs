use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn attack_and_release_follow_their_time_constants_at_different_rates() {
    for rate in [1000, 44100, 48000, 96000] {
        let options = AudioEnvelopeOptions {
            attack_ms: 10.0,
            release_ms: 100.0,
            hop_size: 1,
            ..Default::default()
        };
        let mut analyzer = EnvelopeAnalyzer::new(&options, rate, None).unwrap();
        let shared = analyzer.shared();
        assert_eq!(shared.read(), None);
        let attack = (rate / 100) as usize;
        analyzer.analyze(&vec![1.0; attack], 1, rate, 77);
        let peak = shared.read().unwrap();
        assert!((peak.level - (1.0 - (-1.0_f32).exp())).abs() < 1e-6);
        assert_eq!(peak.dsp_sample, 77 + attack as u64);
        let release = (rate / 10) as usize;
        analyzer.analyze(&vec![0.0; release], 1, rate, peak.dsp_sample);
        let tail = shared.read().unwrap();
        assert!((tail.level - peak.level * (-1.0_f32).exp()).abs() < 1e-6);
        assert_eq!(tail.sample_rate, rate);
    }
}

#[test]
fn rms_combines_channel_power_without_cancelling_opposite_phase() {
    let options = AudioEnvelopeOptions {
        attack_ms: 0.0,
        release_ms: 0.0,
        hop_size: 1,
        mode: AudioEnvelopeMode::Rms,
    };
    let mut analyzer = EnvelopeAnalyzer::new(&options, 48000, None).unwrap();
    analyzer.analyze(&[0.75, -0.75], 2, 48000, 0);
    assert_eq!(analyzer.shared.read().unwrap().level, 0.75);
    analyzer.analyze(&[1.0, 0.0], 2, 48000, 1);
    assert!((analyzer.shared.read().unwrap().level - 0.5_f32.sqrt()).abs() < 1e-6);
    analyzer.analyze(&[f32::NAN, f32::INFINITY], 2, 48000, 2);
    assert_eq!(analyzer.shared.read().unwrap().level, 0.0);
    analyzer.analyze(&[f32::MAX, -f32::MAX], 2, 48000, 3);
    assert_eq!(analyzer.shared.read().unwrap().level, f32::MAX);
}

#[test]
fn publication_and_envelope_are_independent_of_callback_partitioning() {
    let options = AudioEnvelopeOptions {
        hop_size: 19,
        ..Default::default()
    };
    let mut whole = EnvelopeAnalyzer::new(&options, 48000, None).unwrap();
    let mut split = EnvelopeAnalyzer::new(&options, 48000, None).unwrap();
    let samples: Vec<f32> = (0..2048).map(|i| (i as f32 * 0.07).sin()).collect();
    whole.analyze(&samples, 2, 48000, 100);
    let mut clock = 100;
    for block in samples.chunks(14) {
        split.analyze(block, 2, 48000, clock);
        clock += (block.len() / 2) as u64;
    }
    assert_eq!(whole.shared.read(), split.shared.read());
    assert_eq!(whole.shared.read().unwrap().sequence, 1024 / 19);
    assert_eq!(whole.shared.read().unwrap().dsp_sample, 100 + 1024 / 19 * 19);
}

#[test]
fn reset_retune_and_processing_do_not_allocate() {
    let options = AudioEnvelopeOptions {
        hop_size: 2,
        attack_ms: 0.0,
        release_ms: 0.0,
        ..Default::default()
    };
    let mut analyzer = EnvelopeAnalyzer::new(&options, 48000, None).unwrap();
    let shared = analyzer.shared();
    let operations = measure_memory_operations(|| {
        analyzer.analyze(&[0.0, -2.0, 0.0, 1.0], 1, 48000, 0);
        assert_eq!(shared.read().unwrap().level, 1.0);
        shared.request_reset();
        analyzer.analyze(&[0.5], 1, 48000, 4);
        assert_eq!(
            shared.read().unwrap(),
            AudioEnvelopeSnapshot {
                level: 0.0,
                sample_rate: 48000,
                dsp_sample: 4,
                sequence: 3
            }
        );
        analyzer.analyze(&[0.5], 1, 48000, 5);
        assert_eq!(shared.read().unwrap().level, 0.5);
        analyzer.analyze(&[0.25, 0.25], 1, 44100, 6);
        assert_eq!(
            shared.read().unwrap(),
            AudioEnvelopeSnapshot {
                level: 0.25,
                sample_rate: 44100,
                dsp_sample: 8,
                sequence: 6
            }
        );
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
}

#[test]
fn invalid_options_are_rejected() {
    for options in [
        AudioEnvelopeOptions {
            attack_ms: f32::NAN,
            ..Default::default()
        },
        AudioEnvelopeOptions {
            attack_ms: -1.0,
            ..Default::default()
        },
        AudioEnvelopeOptions {
            release_ms: f32::INFINITY,
            ..Default::default()
        },
        AudioEnvelopeOptions {
            release_ms: 60_001.0,
            ..Default::default()
        },
        AudioEnvelopeOptions {
            hop_size: 0,
            ..Default::default()
        },
        AudioEnvelopeOptions {
            hop_size: 65_537,
            ..Default::default()
        },
    ] {
        assert!(EnvelopeAnalyzer::new(&options, 48000, None).is_err());
    }
    assert!(EnvelopeAnalyzer::new(&AudioEnvelopeOptions::default(), 0, None).is_err());
}

#[test]
fn readers_get_one_publication() {
    let shared = Arc::new(EnvelopeShared::default());
    let writer = {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || {
            for index in 1..=100_000 {
                shared.publish(index as f32, index, u64::from(index) * 256);
            }
        })
    };
    loop {
        let finished = writer.is_finished();
        if let Some(snapshot) = shared.read() {
            assert_eq!(snapshot.level, snapshot.sequence as f32);
            assert_eq!(u64::from(snapshot.sample_rate), snapshot.sequence);
            assert_eq!(snapshot.dsp_sample, snapshot.sequence * 256);
        }
        if finished {
            break;
        }
    }
    writer.join().unwrap();
    assert_eq!(shared.read().unwrap().sequence, 100_000);
}

#[test]
fn a_restored_envelope_continues_from_the_saved_level() {
    let options = AudioEnvelopeOptions {
        hop_size: 7,
        ..Default::default()
    };
    let mut original = EnvelopeAnalyzer::new(&options, 48000, None).unwrap();
    original.analyze(&[0.5; 40], 1, 48000, 0);
    assert!(original.shared.read().unwrap().level > 0.0);
    let mut bytes = Vec::new();
    assert_eq!(original.write_snapshot(&mut bytes).unwrap(), bytes.len());
    let mut restored = EnvelopeAnalyzer::new(&options, 48000, None).unwrap();
    restored.restore_snapshot(&bytes).unwrap();
    assert_eq!(restored.shared.read(), original.shared.read());
    original.analyze(&[0.25; 9], 1, 48000, 40);
    restored.analyze(&[0.25; 9], 1, 48000, 40);
    assert_eq!(restored.shared.read(), original.shared.read());
    assert_eq!(restored.shared.read().unwrap().sequence, 7);
}
