use super::*;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::AudioBankAsset;
use acacia_audio_event_model::AudioEvent;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::stinger::MusicSync;
use acacia_audio_mixer::event::transition_status::AudioTransitionPhase;

fn chain_event(clip: &str, next: &str) -> AudioEventDefinition {
    let mut data = definition(Instrument::Single { clip: clip.into() });
    data.timeline.transitions = vec![jump_to(next, MusicSync::NextBeat, Quantization::Immediate)];
    data
}

fn chain(h: &mut Harness) -> AudioEventId {
    h.clip("a", 200 * SECOND);
    h.clip("b", 200 * SECOND);
    load(h, "a", chain_event("a", "b"));
    load(h, "b", chain_event("b", "a"));
    let root = h.events.create(Arc::new(chain_event("a", "b"))).unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    root
}

/// One hop, returning the worst allocation count of the ticks between it being
/// asked for and its predecessor being gone.
fn hop(h: &mut Harness, root: AudioEventId, block: usize) -> u64 {
    trigger(h, root);
    let boundary = status(h, root).start_sample.expect("selected boundary");
    let mut worst = 0;
    while h.beat.clock_sample() < boundary + 2 * block as u64 {
        h.render(block);
        let measured = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
        worst = worst.max(measured.allocations);
    }
    let settled = status(h, root);
    assert_eq!(settled.phase, AudioTransitionPhase::Started);
    assert_eq!(settled.start_sample, Some(boundary));
    worst
}

/// What a tick costs with no event at all. The shared beat clock allocates when
/// it moves and again when it crosses a beat, which every hop here lands on.
fn idle_tick_allocations(block: usize) -> u64 {
    let mut h = Harness::new(256);
    let mut worst = 0;
    while h.beat.clock_sample() < 2 * SECOND as u64 {
        h.render(block);
        let measured = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
        worst = worst.max(measured.allocations);
    }
    worst
}

#[test]
fn a_long_chain_stays_flat_and_returns_its_memory() {
    let block = 480;
    let idle = idle_tick_allocations(block);
    let mut h = Harness::new(1024);
    let root = chain(&mut h);
    let memory = h.audio.memory().clone();
    for _ in 0..4 {
        hop(&mut h, root, block);
    }
    let children = h.events.instances.len();
    let reserved = memory.usage(None).reserved_bytes;
    assert_eq!(children, 2, "the root and the playing destination");

    for hop_index in 0..200 {
        let worst = hop(&mut h, root, block);
        assert!(
            worst <= idle,
            "hop {hop_index}: a tick made {worst} allocations, an idle one {idle}"
        );
        assert_eq!(h.events.instances.len(), children, "hop {hop_index}");
        let child = h.events.child(root).unwrap().expect("current destination");
        assert!(
            h.events.instance(child).unwrap().nested.children.is_empty(),
            "hop {hop_index}: the chain must not deepen"
        );
        assert_eq!(
            h.events.instance(root).unwrap().nested.children.retiring.len(),
            0,
            "hop {hop_index}: the predecessor must be released"
        );
        assert_eq!(memory.usage(None).reserved_bytes, reserved, "hop {hop_index}");
    }
    assert_eq!(h.events.state(root), EventState::Playing);
    let output = h.render(block);
    assert!(output.iter().any(|sample| *sample > 0.0));

    h.events.stop(root, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(block);
    h.tick();
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
    h.events.release(root).unwrap();
    assert!(h.events.instances.is_empty());
    assert!(
        memory.usage(None).reserved_bytes <= reserved,
        "{} over {reserved}",
        memory.usage(None).reserved_bytes
    );
    assert!(h.render(block).iter().all(|sample| *sample == 0.0));
}

#[test]
fn bank_closure_over_a_cycle_terminates_and_retains_both_events() {
    let mut h = Harness::new(256);
    let banks = h.audio.banks().clone();
    let clips = banks.create("clips").unwrap();
    let definitions = banks.create("definitions").unwrap();
    let tone = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tone);
    acacia_loader::engine::handle_set_loaded(
        &tone,
        AudioClip::buffered(vec![0.5; 8 * SECOND].into(), 48_000, 1, 8 * SECOND as u64, 8.0),
    );
    let first = Handle::new(AssetId::new());
    let second = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&first);
    acacia_loader::engine::handle_set_loading(&second);
    let cycle = |next: &Handle<AudioEvent>| {
        let mut data = definition(Instrument::Single {
            clip: tone.id().to_string(),
        });
        data.timeline.transitions = vec![jump_to(
            &next.id().to_string(),
            MusicSync::NextBeat,
            Quantization::Immediate,
        )];
        data
    };
    acacia_loader::engine::handle_set_loaded(&first, AudioEvent::from(cycle(&second)));
    acacia_loader::engine::handle_set_loaded(&second, AudioEvent::from(cycle(&first)));
    banks
        .insert(clips, "tone", AudioBankAsset::try_from(&tone).unwrap())
        .unwrap();
    for (name, handle) in [("first", &first), ("second", &second)] {
        banks
            .insert(definitions, name, AudioBankAsset::try_from(handle).unwrap())
            .unwrap();
    }

    let root = h
        .events
        .create(Arc::clone(acacia_audio_event_model::engine::event_definition(
            &first.get().unwrap(),
        )))
        .unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    for bank in [clips, definitions] {
        assert_eq!(banks.info(bank).unwrap().residency_leases, 1);
        banks.unload(bank).unwrap();
    }
    // Unloading leaves the leased closure: both ends of the cycle still resolve.
    acacia_loader::engine::handle_set_missing(&tone);
    acacia_loader::engine::handle_set_missing(&first);
    acacia_loader::engine::handle_set_missing(&second);
    h.tick();
    for _ in 0..3 {
        hop(&mut h, root, 480);
    }
    assert!(h.render(480).iter().any(|sample| *sample > 0.0));

    h.events.stop(root, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    h.tick();
    assert_eq!(h.events.state(root), EventState::Stopped);
    h.events.release(root).unwrap();
    for bank in [clips, definitions] {
        assert!(banks.info(bank).is_err());
    }
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
}

#[test]
fn a_chain_can_return_to_its_first_event_through_the_nested_check() {
    // The same definition on both ends is a hop, not a nesting.
    let mut h = Harness::new(256);
    h.clip("a", 8 * SECOND);
    let looping = chain_event("a", "self");
    load(&mut h, "self", looping.clone());
    let root = h.events.create(Arc::new(looping)).unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    hop(&mut h, root, 480);
    hop(&mut h, root, 480);
    assert_eq!(h.events.instances.len(), 2);
}
