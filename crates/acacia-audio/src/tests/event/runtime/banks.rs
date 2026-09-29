use super::*;

#[test]
fn bank_clip_references_play_through_the_event_resolver_and_unload_keeps_running_voices() {
    let mut h = Harness::new(32);
    let banks = h.audio.banks().clone();
    let bank = banks.create("music").unwrap();
    let source = AudioClip::buffered(vec![0.5; 480].into(), 48_000, 1, 480, 0.01);
    banks.insert_clip(bank, "tone", &source).unwrap();
    drop(source);
    let reference = banks.clip_reference(bank, "tone").unwrap();
    let definition = Arc::new(definition(Instrument::Single { clip: reference }));
    let id = h.events.create(definition.clone()).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    banks.unload(bank).unwrap();
    assert!(h.render(64).iter().any(|sample| *sample > 0.0));
    assert_eq!(banks.sample_memory().pcm_bytes, 1920);
    let missing = h.events.create(definition).unwrap();
    h.events.start(missing, Quantization::Immediate).unwrap();
    h.tick();
    assert!(h.events.instance(missing).unwrap().error().is_some());
    h.render(1024);
    h.tick();
    assert_eq!(banks.sample_memory().pcm_bytes, 0);
}
