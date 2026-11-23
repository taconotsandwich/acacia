use super::*;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::event::concurrency::ConcurrencyRule;
use acacia_audio_mixer::event::concurrency::ConcurrencySettings;
use acacia_audio_mixer::event::ducking::ConcurrencyDucking;

#[test]
fn group_configuration_admits_names_and_slots_before_allocating() {
    let mut h = Harness::new(8);
    let memory = h.audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let name = "group".repeat(40);
    assert_eq!(h.audio.concurrency_settings(&name), None);
    for available in [0, name.len() as u64] {
        memory.set_limit(None, baseline + available).unwrap();
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                assert!(matches!(
                    h.audio
                        .configure_concurrency(&name, ConcurrencySettings::default()),
                    Err(AudioError::MemoryBudget { .. })
                ));
            });
        assert_eq!(operations.allocations, 0, "{operations:?}");
        assert_eq!(operations.deallocations, 0);
        assert_eq!(h.audio.concurrency_settings(&name), None);
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
    }
    memory.set_limit(None, u64::MAX).unwrap();
    h.audio
        .configure_concurrency(&name, ConcurrencySettings::default())
        .unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > baseline + name.len() as u64);
    memory.set_limit(None, retained).unwrap();
    h.audio
        .configure_concurrency(&name, settings(ConcurrencyRule::StopOldest))
        .unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    h.audio.remove_concurrency(&name).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn refused_admission_preserves_victims_history_and_memory_at_each_growth_step() {
    let mut failures = 0;
    let mut successes = 0;
    for available in [0, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192] {
        let mut h = Harness::new(16);
        h.audio
            .configure_concurrency(
                "shared",
                ConcurrencySettings {
                    retrigger_seconds: 1.0,
                    ..settings(ConcurrencyRule::StopOldest)
                },
            )
            .unwrap();
        let first = create(&mut h, "first", &["shared"]);
        let next = create(&mut h, "next", &["shared"]);
        start(&mut h, first);
        h.engine.advance_clock(48_000);
        let memory = h.audio.memory();
        let retained = memory.usage(None).reserved_bytes;
        memory.set_limit(None, retained + available).unwrap();
        match h.events.start(next, Quantization::Immediate) {
            Err(AudioError::MemoryBudget { .. }) => {
                failures += 1;
                assert_eq!(h.events.state(first), EventState::Playing);
                assert_eq!(h.events.state(next), EventState::Created);
                assert_eq!(memory.usage(None).reserved_bytes, retained);
                assert_eq!(h.audio.concurrency_diagnostics().stolen, 0);
                memory.set_limit(None, u64::MAX).unwrap();
                start(&mut h, next);
            }
            Ok(()) => successes += 1,
            Err(error) => panic!("unexpected admission error: {error}"),
        }
        assert_eq!(h.events.state(first), EventState::Stopping);
        assert_eq!(h.events.state(next), EventState::Playing);
        drop(h);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    assert!(
        failures >= 3 && successes >= 1,
        "failures={failures}, successes={successes}"
    );
}

#[test]
fn ducking_updates_reuse_admitted_rank_storage_for_all_eight_groups() {
    let mut h = Harness::new(32);
    let groups = ["a", "b", "c", "d", "e", "f", "g", "h"];
    for name in groups {
        h.audio
            .configure_concurrency(
                name,
                ConcurrencySettings {
                    max_count: 8,
                    ducking: ConcurrencyDucking {
                        volume_scale: 0.9,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .unwrap();
    }
    let ids: Vec<_> = (0..8)
        .map(|index| create(&mut h, &format!("member-{index}"), &groups))
        .collect();
    for id in &ids {
        start(&mut h, *id);
    }
    h.tick();
    let memory = h.audio.memory();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    for _ in 0..4 {
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        assert_eq!(memory.usage(None).reserved_bytes, retained);
    }
    for (index, id) in ids.iter().enumerate() {
        let gain = h.events.instance(*id).unwrap().ducking.envelope.target;
        let expected = 0.9_f32.powi((7 - index) as i32).powi(8);
        assert!(
            (gain - expected).abs() < 1e-6,
            "member={index}: {gain} vs {expected}"
        );
    }
    drop(h);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
