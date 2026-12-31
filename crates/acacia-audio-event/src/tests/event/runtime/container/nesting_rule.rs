//! The nesting rule documents are held to, against the runtime that plays them:
//! what the rule passes plays, and what it refuses the runtime refuses.

use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::engine::loaded_event;
use acacia_audio_event_model::reference::MAX_EVENT_NESTING;

fn nested(name: &str, event: &str) -> AudioEventDefinition {
    let mut event = definition(Instrument::Nested {
        event: event.into(),
        parameters: Default::default(),
        inherit_parameters: false,
        inherit_bus: false,
    });
    event.name = name.into();
    event
}

/// Whether the rule refuses `root` in the project `h` holds.
fn refused(h: &Harness, root: &AudioEventDefinition) -> bool {
    root.validate_nesting("root", |reference| {
        let event = loaded_event(h.definitions.get(reference)?)?;
        Some((reference.to_owned(), AudioEventDefinition::clone(&event)))
    })
    .is_err()
}

/// Start `root` and give its children every tick they take to start.
fn play(h: &mut Harness, root: Arc<AudioEventDefinition>, ticks: usize) -> AudioEventId {
    let id = h.events.create(root).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    for _ in 0..ticks {
        h.tick();
        h.render(64);
    }
    id
}

/// `levels` events, each nesting the next and the last playing a tone: the
/// rule's verdict on the first, and whether the runtime sounds the tone.
fn chain(levels: usize) -> (bool, bool) {
    let mut h = Harness::new(256);
    tone(&mut h, "tone", 480_000, 0.25);
    let leaf_name = format!("e{}", levels - 1);
    let mut leaf = definition(Instrument::Single { clip: "tone".into() });
    leaf.name.clone_from(&leaf_name);
    asset(&mut h, &leaf_name, leaf);
    for level in 1..levels - 1 {
        asset(
            &mut h,
            &format!("e{level}"),
            nested(&format!("e{level}"), &format!("e{}", level + 1)),
        );
    }
    let root = nested("root", "e1");
    let refused = refused(&h, &root);
    play(&mut h, Arc::new(root), levels * 2);
    let sounds = h.render(64).iter().any(|sample| *sample != 0.0);
    (refused, sounds)
}

#[test]
fn the_deepest_nesting_the_rule_passes_is_the_deepest_the_runtime_plays() {
    assert_eq!(chain(MAX_EVENT_NESTING), (false, true));
    assert_eq!(chain(MAX_EVENT_NESTING + 1), (true, false));
}

#[test]
fn a_cycle_the_rule_refuses_the_runtime_refuses() {
    let mut h = Harness::new(256);
    asset(&mut h, "a", nested("a", "b"));
    asset(&mut h, "b", nested("b", "a"));
    let a = loaded_event(&h.definitions["a"]).unwrap();
    assert!(refused(&h, &a));
    let id = play(&mut h, Arc::clone(&a), 8);
    let error = h.events.instance(id).unwrap().error().unwrap().to_owned();
    assert!(error.contains("event reference cycle"), "{error}");
}
