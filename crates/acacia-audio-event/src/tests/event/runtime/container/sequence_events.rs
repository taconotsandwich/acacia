use super::*;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::SelectionMode;
use acacia_audio_event_model::schema::SequenceMode;

#[test]
fn event_entries_play_in_order_after_the_clips() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 4_800, A);
    short_leaf(&mut h, "x", 4_800, B);
    short_leaf(&mut h, "y", 4_800, C);
    let id = begin(
        &mut h,
        sequence(SequenceMode::Continuous, &["a"], &["x", "y"], 2, Fade::NONE),
    );
    h.tick();
    let output = play(&mut h, 64, 32_000);
    assert_eq!(
        order(&output),
        [gain(A), gain(B), gain(C), gain(A), gain(B), gain(C)]
    );
    spans(&output, &[(0, 4_800, A), (4_800, 9_600, B)]);
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn a_clip_crossfades_into_an_event_entry() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 9_600, A);
    short_leaf(&mut h, "x", 9_600, B);
    let id = begin(
        &mut h,
        sequence(SequenceMode::Continuous, &["a"], &["x"], 1, overlap()),
    );
    h.tick();
    let output = play(&mut h, 64, 17_000);
    spans(&output, &[(0, 7_200, A), (9_600, 16_800, B)]);
    for elapsed in [0, OVERLAP / 2, OVERLAP - 1] {
        crossfading(&output, 7_200 + elapsed, A, B, elapsed);
    }
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn a_stop_reaches_an_event_entry() {
    let mut h = Harness::new(256);
    leaf(&mut h, "x", B);
    let id = begin(
        &mut h,
        sequence(SequenceMode::Continuous, &[], &["x"], 1, Fade::NONE),
    );
    h.tick();
    level(&h.render(64), B);
    h.tick();
    h.events.stop(id, Fade::linear(0.01)).unwrap();
    h.tick();
    play(&mut h, 64, 960);
    assert_eq!(h.events.state(id), EventState::Stopped);
    level(&h.render(64), 0.0);
}

#[test]
fn a_pause_reaches_an_event_entry_and_holds_the_next_one() {
    let mut h = Harness::new(4096);
    short_leaf(&mut h, "x", 4_800, A);
    short_leaf(&mut h, "y", 4_800, B);
    let id = begin(
        &mut h,
        sequence(SequenceMode::Continuous, &[], &["x", "y"], 1, Fade::NONE),
    );
    h.tick();
    let before = play(&mut h, 64, 960);
    h.events.pause(id).unwrap();
    h.tick();
    let paused = play(&mut h, 64, 4_800);
    h.events.resume(id).unwrap();
    h.tick();
    let after = play(&mut h, 64, 12_000);
    spans(&before, &[(0, 960, A)]);
    // A child sees the pause one update after its parent does.
    spans(&paused[2 * 128..], &[(0, 4_672, 0.0)]);
    assert_eq!(order(&after), [gain(A), gain(B)]);
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn random_over_a_continuous_sequence_over_a_blend_renders_in_order() {
    let mut h = Harness::new(256);
    tone(&mut h, "a", 4_800, A);
    tone(&mut h, "high", 4_800, C);
    short_leaf(&mut h, "low", 4_800, B);
    let mut blend = definition(Instrument::Layered {
        layers: vec![
            EventLayer {
                event: Some("low".into()),
                ..Default::default()
            },
            EventLayer {
                clip: "high".into(),
                ..Default::default()
            },
        ],
    });
    blend.name = "blend".into();
    asset(&mut h, "blend", blend);
    asset(
        &mut h,
        "sequence",
        sequence(SequenceMode::Continuous, &["a"], &["blend"], 1, Fade::NONE),
    );
    let mut root = definition(Instrument::Multi {
        clips: Vec::new(),
        selection: SelectionMode::Random,
        events: names(&["sequence"]),
        sequence: None,
    });
    root.name = "root".into();
    let id = begin(&mut h, root);
    h.tick();
    let output = play(&mut h, 64, 10_000);
    spans(
        &output,
        &[(0, 4_800, A), (4_800, 9_600, B + C), (9_700, 10_000, 0.0)],
    );
    assert_eq!(h.events.state(id), EventState::Stopped);
}
