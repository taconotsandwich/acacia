use super::*;
use acacia_audio_core::AudioMemoryCategory;
use acacia_audio_device::AudioEventDefinition;
use acacia_audio_device::Instrument;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::event::AudioEventId;

const FADE_FRAMES: usize = 4_800;

fn fade() -> Fade {
    Fade::linear(FADE_FRAMES as f32 / 48_000.0)
}

fn single(clip: &str) -> AudioEventDefinition {
    definition(Instrument::Single { clip: clip.into() })
}

/// A parent playing the clip `old`, with `new` loaded for a replacement.
fn playing(h: &mut Harness) -> (AudioEventId, AudioEventId) {
    h.clip("old", 96_000);
    h.clip("new", 96_000);
    asset(h, "old", single("old"));
    let root = begin(h, reference("root", "old"));
    h.tick();
    let old = h.events.child(root).unwrap().unwrap();
    level(&h.render(16), 1.0);
    h.tick();
    (root, old)
}

/// The sequence a selecting instrument runs on a live reselect: room first,
/// then the new child, and only then does anything about the old child change.
fn replace(
    h: &mut Harness,
    root: AudioEventId,
    next: AudioEventDefinition,
    fade: Fade,
) -> AudioEventId {
    let memory = h.audio.memory();
    let mut instance = h.events.instances.remove(&root).unwrap();
    h.events.updating += 1;
    let growth = instance
        .nested
        .children
        .retiring
        .prepare_growth(1, &memory)
        .unwrap();
    let next = h
        .events
        .start_child(root, &instance, Arc::new(next), "next", &Default::default())
        .unwrap();
    instance.nested.children.retiring.commit_growth(growth);
    h.events.replace_child(&mut instance, next, fade).unwrap();
    h.events.updating -= 1;
    h.events.store_updated(root, instance);
    next
}

fn retiring(h: &Harness, root: AudioEventId) -> Vec<AudioEventId> {
    h.events
        .instances
        .get(&root)
        .unwrap()
        .nested
        .children
        .retiring[..]
        .to_vec()
}

#[test]
fn retiring_child_finishes_its_fade_under_the_new_current_child() {
    let mut h = Harness::new(64);
    let (root, old) = playing(&mut h);
    let new = replace(&mut h, root, single("new"), fade());
    assert_eq!(h.events.child(root).unwrap(), Some(new));
    assert_eq!(retiring(&h, root), [old]);
    h.tick();
    assert_eq!(h.events.state(old), EventState::Stopping);
    assert_eq!(h.events.state(new), EventState::Playing);
    assert_eq!(h.events.state(root), EventState::Playing);

    let single_voice = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
    let both = h.render(16);
    assert!(both[0] > single_voice * 1.9, "{both:?}");

    h.render(FADE_FRAMES);
    h.tick();
    assert!(h.events.instance(old).is_none());
    assert!(retiring(&h, root).is_empty());
    assert_eq!(h.events.child(root).unwrap(), Some(new));
    assert_eq!(h.events.state(root), EventState::Playing);
    level(&h.render(16), 1.0);
}

#[test]
fn parent_outlasts_an_ended_current_child_until_the_last_fade() {
    let mut h = Harness::new(64);
    let (root, old) = playing(&mut h);
    h.clip("short", 8);
    let new = replace(&mut h, root, single("short"), fade());
    h.tick();
    h.render(64);
    h.tick();
    h.render(1);
    h.tick();

    assert!(h.events.instance(new).is_none());
    assert_eq!(h.events.child(root).unwrap(), None);
    assert_eq!(retiring(&h, root), [old]);
    assert_eq!(h.events.state(root), EventState::Stopping);
    assert_eq!(h.events.instances.len(), 2, "no replay under the tail");

    h.render(FADE_FRAMES);
    h.tick();
    h.render(1);
    h.tick();
    assert!(h.events.instance(old).is_none());
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert_eq!(h.events.child(root).unwrap(), None);

    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let again = h.events.child(root).unwrap().unwrap();
    assert_ne!(again, old);
    level(&h.render(16), 1.0);
}

#[test]
fn stopping_parent_waits_for_retiring_children() {
    let mut h = Harness::new(64);
    let (root, old) = playing(&mut h);
    let new = replace(&mut h, root, single("new"), fade());
    h.tick();
    h.render(1);
    h.events.stop(root, Fade::NONE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    h.render(1);
    h.tick();

    assert!(h.events.instance(new).is_none());
    assert_eq!(retiring(&h, root), [old]);
    assert_eq!(h.events.state(root), EventState::Stopping);

    h.render(FADE_FRAMES);
    h.tick();
    assert!(h.events.instance(old).is_none());
    assert_eq!(h.events.state(root), EventState::Stopped);
}

#[test]
fn failed_parent_waits_for_retiring_children() {
    let mut h = Harness::new(64);
    let (root, old) = playing(&mut h);
    replace(&mut h, root, single("new"), fade());
    h.tick();
    h.render(1);
    h.events.instances.get_mut(&root).unwrap().seek = Some(f64::NAN);
    h.tick();
    h.render(1);
    h.tick();

    assert!(h.events.instance(root).unwrap().error.is_some());
    assert_eq!(retiring(&h, root), [old]);
    assert_eq!(h.events.state(root), EventState::Stopping);

    h.render(FADE_FRAMES);
    h.tick();
    assert!(h.events.instance(old).is_none());
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert!(h.events.instance(root).unwrap().error.is_some());
}

#[test]
fn refused_retiring_room_keeps_the_current_child() {
    let mut h = Harness::new(64);
    let (root, old) = playing(&mut h);
    let memory = h.audio.memory();
    let category = Some(AudioMemoryCategory::Dsp);
    memory
        .set_limit(category, memory.usage(category).reserved_bytes)
        .unwrap();
    let growth = h
        .events
        .instances
        .get(&root)
        .unwrap()
        .nested
        .children
        .retiring
        .prepare_growth(1, &memory);
    assert!(matches!(growth, Err(AudioError::MemoryBudget { .. })));
    memory.set_limit(category, u64::MAX).unwrap();

    assert_eq!(h.events.child(root).unwrap(), Some(old));
    assert!(retiring(&h, root).is_empty());
    h.tick();
    assert_eq!(h.events.state(old), EventState::Playing);
    level(&h.render(16), 1.0);
}

#[test]
fn retiring_and_reaping_do_not_allocate() {
    let mut h = Harness::new(64);
    let (root, old) = playing(&mut h);
    replace(&mut h, root, single("new"), fade());
    h.tick();
    // Any tick that sees the clock move allocates in the beat tracker, so
    // reaping is measured against a tick that has nothing to reap.
    h.render(16);
    let idle = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert!(h.events.instance(old).is_some());
    h.render(FADE_FRAMES);
    let reaping = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
    assert_eq!(reaping.allocations, idle.allocations);
    assert!(h.events.instance(old).is_none());
    assert!(retiring(&h, root).is_empty());

    let memory = h.audio.memory();
    let mut instance = h.events.instances.remove(&root).unwrap();
    h.events.updating += 1;
    let capacity = instance.nested.children.retiring.capacity();
    assert!(capacity > 0);
    let previous = instance.nested.children.current;
    let next = h
        .events
        .start_child(
            root,
            &instance,
            Arc::new(single("old")),
            "again",
            &Default::default(),
        )
        .unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        let growth = instance
            .nested
            .children
            .retiring
            .prepare_growth(1, &memory)
            .unwrap();
        instance.nested.children.retiring.commit_growth(growth);
        h.events
            .replace_child(&mut instance, next, Fade::NONE)
            .unwrap();
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(instance.nested.children.retiring.capacity(), capacity);
    assert_eq!(Some(instance.nested.children.retiring[0]), previous);
    h.events.updating -= 1;
    h.events.store_updated(root, instance);
}

#[test]
fn retiring_nested_child_is_reaped_in_the_pass_its_leaf_ends() {
    let mut h = Harness::new(64);
    h.clip("leaf", 96_000);
    h.clip("new", 96_000);
    asset(&mut h, "leaf", single("leaf"));
    asset(&mut h, "mid", reference("mid", "leaf"));
    let root = begin(&mut h, reference("root", "mid"));
    h.tick();
    let mid = h.events.child(root).unwrap().unwrap();
    let leaf = h.events.child(mid).unwrap().unwrap();
    h.render(16);
    h.tick();

    replace(&mut h, root, single("new"), fade());
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(h.events.state(mid), EventState::Stopping);
    assert_eq!(h.events.state(leaf), EventState::Stopping);
    assert_eq!(retiring(&h, root), [mid]);

    h.render(FADE_FRAMES);
    h.tick();
    assert!(h.events.instance(leaf).is_none());
    assert!(h.events.instance(mid).is_none());
    assert!(retiring(&h, root).is_empty());
    assert_eq!(h.events.state(root), EventState::Playing);
}
