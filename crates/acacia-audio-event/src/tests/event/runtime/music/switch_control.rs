use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_event_model::stinger::MusicSync;
use acacia_audio_event_model::{stinger::Stinger, stinger::StingerTable};
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;
use acacia_audio_mixer::{config::AudioBusConfig, config::AudioMixerSettings};

/// A clip that has not loaded yet, for the event `path` to wait on.
fn loading(h: &mut Harness, path: &str) -> Handle<AudioClip> {
    let clip = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&clip);
    h.clips.insert(path.into(), clip.clone());
    clip
}

fn load_ramp(clip: &Handle<AudioClip>) {
    acacia_loader::engine::handle_set_loaded(
        clip,
        AudioClip::buffered(
            (0..SECOND)
                .map(|frame| frame as f32 / SECOND as f32)
                .collect::<Vec<_>>()
                .into(),
            48_000,
            1,
            SECOND as u64,
            1.0,
        ),
    );
}

fn assert_plays_on(output: &[f32], from: u64, to: u64, what: &str) {
    for sample in from..to {
        exact(output, sample, 0.5, what);
    }
}

#[test]
fn a_new_selection_before_the_sync_point_is_close_replaces_the_move() {
    for block in BLOCKS {
        let mut h = harness();
        let data = switching(container(vec![
            rule(ANY, named("stone"), MusicSync::NextBar),
            rule(ANY, named("water"), MusicSync::NextBeat),
        ]));
        let root = begin(&mut h, data);
        let mut output = render_to(&mut h, 4_800, block);
        select(&mut h, root, "stone");
        h.tick();
        assert_eq!(h.events.instances.len(), 2, "nothing started yet");
        output.extend(render_to(&mut h, 9_600, block));
        select(&mut h, root, "water");
        h.tick();
        output.extend(render_to(&mut h, BEAT + 1024, block));
        exact(&output, BEAT - 1, 0.5, "the replacement");
        exact(&output, BEAT, water(0), "the replacement");
        exact(&output, BEAT + 1, water(1), "the replacement");
    }
}

#[test]
fn a_new_selection_takes_back_a_move_whose_destination_is_waiting() {
    for block in BLOCKS {
        let mut h = harness();
        loading(&mut h, "stone");
        let root = begin(&mut h, every_move(MusicSync::NextBeat));
        let mut output = render_to(&mut h, 9_600, block);
        select(&mut h, root, "stone");
        h.tick();
        assert_eq!(h.events.instances.len(), 3, "stone is waiting");
        select(&mut h, root, "water");
        h.tick();
        output.extend(render_to(&mut h, BEAT + 1024, block));
        exact(&output, BEAT - 1, 0.5, "the replacement");
        exact(&output, BEAT, water(0), "the replacement");
        assert_eq!(child_name(&h, root).as_deref(), Some("water"));
        settle(&mut h);
        assert_eq!(h.events.instances.len(), 2, "stone went");
    }
}

#[test]
fn a_selection_returning_to_the_playing_case_cancels_the_move() {
    for block in BLOCKS {
        let mut h = harness();
        loading(&mut h, "stone");
        let root = begin(&mut h, every_move(MusicSync::NextBeat));
        let child = h.events.child(root).unwrap();
        let mut output = render_to(&mut h, 9_600, block);
        select(&mut h, root, "stone");
        h.tick();
        select(&mut h, root, "grass");
        h.tick();
        output.extend(render_to(&mut h, BEAT + 1024, block));
        assert_plays_on(&output, 0, BEAT + 1024, "cancelled");
        assert_eq!(h.events.child(root).unwrap(), child);
        assert_eq!(error_of(&h, root), None);
        settle(&mut h);
        assert_eq!(h.events.instances.len(), 2);
    }
}

#[test]
fn a_new_selection_after_the_stops_went_lands_first_and_then_moves_on() {
    for block in BLOCKS {
        let mut h = harness();
        let root = begin(&mut h, every_move(MusicSync::NextBeat));
        let mut output = render_to(&mut h, 9_600, block);
        select(&mut h, root, "stone");
        h.tick();
        output.extend(render_to(&mut h, 14_400, block));
        select(&mut h, root, "water");
        h.tick();
        let next = 2 * BEAT;
        output.extend(render_to(&mut h, next + 1024, block));
        assert_hands_over(&output, BEAT, "the move under way lands");
        exact(&output, next - 1, stone(next - BEAT - 1), "and plays on");
        exact(&output, next, water(0), "to the next sync point");
        exact(&output, next + 1, water(1), "to the next sync point");
        assert_eq!(child_name(&h, root).as_deref(), Some("water"));
        settle(&mut h);
        assert_eq!(h.events.instances.len(), 2);
    }
}

#[test]
fn a_missing_destination_keeps_the_segment_playing_and_reports() {
    let absent = |h: &mut Harness| {
        h.definitions.remove("stone");
    };
    let missing = |h: &mut Harness| {
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_missing(&handle);
        h.definitions.insert("stone".into(), handle);
    };
    let ways: [&dyn Fn(&mut Harness); 2] = [&absent, &missing];
    for take_away in ways {
        for block in BLOCKS {
            let mut h = harness();
            take_away(&mut h);
            let root = begin(&mut h, every_move(MusicSync::NextBeat));
            let child = h.events.child(root).unwrap();
            let mut output = render_to(&mut h, 9_600, block);
            select(&mut h, root, "stone");
            h.tick();
            let error = error_of(&h, root).expect("a report");
            assert!(error.contains("destination 'stone'"), "{error}");
            output.extend(render_to(&mut h, 2 * BEAT, block));
            assert_plays_on(&output, 0, 2 * BEAT, "the segment");
            assert_eq!(h.events.child(root).unwrap(), child);
            assert_eq!(h.events.state(root), EventState::Playing);
            assert_eq!(retiring(&h, root), 0);

            // A new selection takes the report back and moves.
            select(&mut h, root, "water");
            h.tick();
            let next = boundary_of(&mut h, root, &MusicSync::NextBeat);
            output.extend(render_to(&mut h, next + 1024, block));
            assert_eq!(error_of(&h, root), None);
            exact(&output, next - 1, 0.5, "the next selection");
            exact(&output, next, water(0), "the next selection");
        }
    }
}

#[test]
fn a_destination_that_turns_up_later_is_moved_to_with_the_report_gone() {
    let mut h = harness();
    h.definitions.remove("stone");
    let root = begin(&mut h, every_move(MusicSync::NextBeat));
    let mut output = render_to(&mut h, 9_600, 480);
    select(&mut h, root, "stone");
    h.tick();
    assert!(error_of(&h, root).is_some());
    define(&mut h, "stone", segment("stone"));
    h.tick();
    output.extend(render_to(&mut h, BEAT + 1024, 480));
    assert_hands_over(&output, BEAT, "turned up");
    assert_eq!(error_of(&h, root), None);
}

#[test]
fn a_full_event_table_keeps_the_segment_and_the_move_catches_up() {
    for block in BLOCKS {
        let mut h = harness();
        let root = begin(&mut h, every_move(MusicSync::NextBeat));
        let child = h.events.child(root).unwrap();
        let capacity = h.events.capacity;
        let mut output = render_to(&mut h, 9_600, block);
        h.events.capacity = h.events.instances.len();
        select(&mut h, root, "stone");
        h.tick();
        assert_eq!(h.events.child(root).unwrap(), child);
        let error = error_of(&h, root).expect("a report");
        assert!(error.contains("capacity"), "{error}");
        output.extend(render_to(&mut h, 30_000, block));
        assert_plays_on(&output, 0, 30_000, "the segment");

        h.events.capacity = capacity;
        h.tick();
        let next = 2 * BEAT;
        output.extend(render_to(&mut h, next + 1024, block));
        assert_hands_over(&output, next, "caught up");
        assert_eq!(error_of(&h, root), None);
    }
}

#[test]
fn a_destination_refused_after_its_bridge_started_keeps_the_segment() {
    let mut h = harness();
    let data = over_a_bridge(&mut h, 0.0, 0.5);
    let root = begin(&mut h, data);
    let child = h.events.child(root).unwrap();
    let capacity = h.events.capacity;
    let mut output = render_to(&mut h, 9_600, 480);
    h.events.capacity = h.events.instances.len() + 1;
    select(&mut h, root, "stone");
    h.tick();
    let error = error_of(&h, root).expect("a report");
    assert!(error.contains("capacity"), "{error}");
    assert_eq!(h.events.child(root).unwrap(), child);
    h.events.capacity = capacity;
    output.extend(render_to(&mut h, BEAT + 4_800, 480));
    assert_plays_on(&output, 0, BEAT + 4_800, "the segment");
    assert_eq!(h.events.child(root).unwrap(), child, "until a new selection");
    assert_eq!(h.events.instances.len(), 2, "the bridge went");

    select(&mut h, root, "water");
    h.tick();
    assert_eq!(error_of(&h, root), None);
}

#[test]
fn a_destination_whose_clip_fails_keeps_the_segment_and_reports() {
    for block in BLOCKS {
        let mut h = harness();
        let clip = loading(&mut h, "stone");
        let root = begin(&mut h, every_move(MusicSync::NextBeat));
        let child = h.events.child(root).unwrap();
        let mut output = render_to(&mut h, 9_600, block);
        select(&mut h, root, "stone");
        h.tick();
        acacia_loader::engine::handle_set_missing(&clip);
        h.tick();
        assert!(error_of(&h, root).is_some());
        assert_eq!(h.events.child(root).unwrap(), child);
        output.extend(render_to(&mut h, BEAT + 1024, block));
        assert_plays_on(&output, 0, BEAT + 1024, "the segment");
        assert_eq!(h.events.state(root), EventState::Playing);
        settle(&mut h);
        assert_eq!(h.events.instances.len(), 2);
    }
}

#[test]
fn an_unknown_marker_or_a_missing_bridge_keeps_the_segment_and_reports() {
    let mut marked = rule(ANY, ANY, MusicSync::NextBeat);
    marked.destination_marker = Some("verse".into());
    let mut bridged = rule(ANY, ANY, MusicSync::NextBeat);
    bridged.bridge = Some("bridge".into());
    for (moving, reported) in [(marked, "case 'stone'"), (bridged, "bridge 'bridge'")] {
        let mut h = harness();
        let root = begin(&mut h, switching(container(vec![moving])));
        let mut output = render_to(&mut h, 9_600, 480);
        select(&mut h, root, "stone");
        h.tick();
        output.extend(render_to(&mut h, BEAT + 1024, 480));
        assert_plays_on(&output, 0, BEAT + 1024, reported);
        let error = error_of(&h, root).expect("a report");
        assert!(error.contains(reported), "{error}");
        assert_eq!(h.events.instances.len(), 2);
    }
}

#[test]
fn a_cycle_is_refused_with_the_segment_playing() {
    let mut h = harness();
    let mut switch = container(vec![rule(ANY, ANY, MusicSync::Immediate)]);
    switch.cases[1].event = "music".into();
    define(&mut h, "music", switching(switch));
    let looped = h.definitions["music"].get().unwrap();
    let root = h
        .events
        .create(Arc::clone(acacia_audio_event_model::engine::event_definition(&looped)))
        .unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(root).unwrap();
    let mut output = render_to(&mut h, 480, 480);
    select(&mut h, root, "stone");
    h.tick();
    assert_eq!(h.events.child(root).unwrap(), child);
    let error = error_of(&h, root).expect("a report");
    assert!(error.contains("cycle"), "{error}");
    output.extend(render_to(&mut h, 960, 480));
    assert_plays_on(&output, 0, 960, "the segment");
}

#[test]
fn a_missing_event_with_nothing_playing_ends_the_switch_with_the_report() {
    let mut h = harness();
    h.definitions.remove("grass");
    let root = begin(&mut h, every_move(MusicSync::NextBeat));
    settle(&mut h);
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert!(error_of(&h, root).is_some());
}

#[test]
fn a_label_with_no_case_and_no_default_fades_the_segment_out_and_ends() {
    let mut leaving = rule(named("grass"), ANY, MusicSync::NextBar);
    leaving.fade_out = AudioFade::linear(0.1);
    let mut h = harness();
    let data = switching(container(vec![leaving]));
    let (root, output) = move_at(&mut h, data, 9_600, "nothing", 16_000, 64);
    let start = 9_600;
    about(&output, start + 2_400, 0.25, "at once, with its fade");
    about(&output, start + 4_900, 0.0, "gone");
    settle(&mut h);
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn a_late_destination_takes_the_next_sync_point() {
    for block in BLOCKS {
        let mut h = harness();
        let clip = loading(&mut h, "stone");
        let root = begin(&mut h, every_move(MusicSync::NextBeat));
        let mut output = render_to(&mut h, 9_600, block);
        select(&mut h, root, "stone");
        h.tick();
        output.extend(render_to(&mut h, 30_000, block));
        assert_eq!(child_name(&h, root).as_deref(), Some("grass"));
        load_ramp(&clip);
        let next = 2 * BEAT;
        output.extend(render_to(&mut h, next + 1024, block));
        assert_plays_on(&output, 0, next, "the segment waits");
        assert_hands_over(&output, next, "the next sync point");
    }
}

#[test]
fn a_destination_late_behind_its_bridge_comes_as_soon_as_it_can() {
    for block in [64, 480] {
        let mut h = harness();
        let clip = loading(&mut h, "stone");
        let data = over_a_bridge(&mut h, 0.0, 0.25);
        let root = begin(&mut h, data);
        let mut output = render_to(&mut h, 9_600, block);
        select(&mut h, root, "stone");
        h.tick();
        output.extend(render_to(&mut h, 40_000, block));
        assert_eq!(child_name(&h, root).as_deref(), Some("stone"));
        // Its bridge left at its exit, and nothing plays until the clip comes.
        let exit = 36_000;
        exact(&output, exit - 1, stone(exit - BEAT - 1), "the bridge");
        assert!(output[exit as usize * 2..].iter().all(|s| *s == 0.0));
        let waited = h.beat.clock_sample();
        load_ramp(&clip);
        h.tick();
        output.extend(render_to(&mut h, waited + 1024, block));
        exact(&output, waited, stone(0), "as soon as it can");
        exact(&output, waited + 1, stone(1), "as soon as it can");
    }
}

#[test]
fn a_destination_failing_behind_its_bridge_ends_the_switch_with_the_report() {
    let mut h = harness();
    let clip = loading(&mut h, "stone");
    let data = over_a_bridge(&mut h, 0.0, 0.25);
    let root = begin(&mut h, data);
    render_to(&mut h, 9_600, 480);
    select(&mut h, root, "stone");
    h.tick();
    render_to(&mut h, 30_000, 480);
    acacia_loader::engine::handle_set_missing(&clip);
    render_to(&mut h, 40_000, 480);
    settle(&mut h);
    assert_eq!(h.events.state(root), EventState::Stopped);
    assert!(error_of(&h, root).is_some());
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn stopping_during_a_move_takes_it_along() {
    for bridged in [false, true] {
        let mut h = harness();
        let data = if bridged {
            over_a_bridge(&mut h, 0.0, 0.5)
        } else {
            every_move(MusicSync::NextBeat)
        };
        let root = begin(&mut h, data);
        render_to(&mut h, 9_600, 480);
        select(&mut h, root, "stone");
        h.tick();
        if bridged {
            render_to(&mut h, 30_000, 480);
        }
        h.events.stop(root, AudioFade::IMMEDIATE).unwrap();
        settle(&mut h);
        assert_eq!(h.events.state(root), EventState::Stopped, "{bridged}");
        assert_eq!(h.events.instances.len(), 1, "{bridged}");
        let output = render_to(&mut h, 60_000, 480);
        assert!(output.iter().all(|sample| *sample == 0.0), "{bridged}");
    }
}

#[test]
fn a_pause_takes_back_a_waiting_move_and_it_comes_back_on_resume() {
    let mut h = harness();
    let clip = loading(&mut h, "stone");
    let root = begin(&mut h, every_move(MusicSync::NextBeat));
    render_to(&mut h, 9_600, 480);
    select(&mut h, root, "stone");
    h.tick();
    assert_eq!(h.events.instances.len(), 3);
    h.events.pause(root).unwrap();
    settle(&mut h);
    assert_eq!(h.events.instances.len(), 2);
    render_to(&mut h, 14_400, 480);
    assert_eq!(h.events.instances.len(), 2, "paused, it does not plan");
    h.events.resume(root).unwrap();
    load_ramp(&clip);
    settle(&mut h);
    let boundary = boundary_of(&mut h, root, &MusicSync::NextBeat);
    let lead = h.beat.clock_sample();
    let output = render_to(&mut h, boundary + 1024, 480);
    let at = (boundary - lead) as usize * 2;
    assert!(output[at - 2] > 0.3, "the segment plays up to it");
    assert!(output[at].abs() < 1.0e-6, "{}", output[at]);
    assert_eq!(child_name(&h, root).as_deref(), Some("stone"));
}

#[test]
fn a_move_whose_stops_went_lands_through_a_pause_and_plays_on_resume() {
    let mut h = harness();
    let root = begin(&mut h, every_move(MusicSync::NextBeat));
    render_to(&mut h, 9_600, 480);
    select(&mut h, root, "stone");
    h.tick();
    render_to(&mut h, 14_400, 480);
    h.events.pause(root).unwrap();
    h.tick();
    render_to(&mut h, 30_000, 480);
    assert_eq!(child_name(&h, root).as_deref(), Some("stone"));
    h.events.resume(root).unwrap();
    h.tick();
    let resumed = render_to(&mut h, 31_000, 480);
    let first = resumed.iter().step_by(2).position(|s| *s != 0.0);
    let first = first.expect("the destination sounds");
    assert!(
        resumed[first * 2] / PAN <= stone(2),
        "it plays from its start, not {}",
        resumed[first * 2]
    );
}

#[test]
fn the_controls_of_the_switch_reach_what_waits_and_what_landed() {
    for block in BLOCKS {
        let mut h = harness();
        let root = begin(&mut h, every_move(MusicSync::NextBeat));
        render_to(&mut h, 9_600, block);
        select(&mut h, root, "stone");
        h.tick();
        h.events.set_volume(root, 0.5).unwrap();
        h.tick();
        let lead = h.beat.clock_sample();
        let output = render_to(&mut h, BEAT + 1024, block);
        let sample = BEAT + 512;
        let actual = output[(sample - lead) as usize * 2];
        let expected = stone(512) * 0.5 * PAN;
        assert!((actual - expected).abs() < 1.0e-4, "{actual} {expected}");
    }
}

#[test]
fn child_options_reach_each_segment() {
    let mut h = Harness::with_config(
        AudioMixerSettings {
            buses: vec![AudioBusConfig {
                name: "Music".into(),
                id: Some(1),
                ..Default::default()
            }],
            ..Default::default()
        },
        256,
    );
    h.clip("grass", 8 * SECOND);
    h.clip("stone", 8 * SECOND);
    for name in ["grass", "stone"] {
        let mut data = segment(name);
        data.parameters = vec![AudioEventParameterInfo {
            name: "weight".into(),
            kind: ParameterKind::Continuous {
                min: 0.0,
                max: 1.0,
                default: 0.0,
            },
            flags: AudioEventParameterFlags::empty(),
        }];
        define(&mut h, name, data);
    }
    let mut switch = container(vec![rule(ANY, ANY, MusicSync::Immediate)]);
    switch.child.parameters = [("weight".to_string(), 0.75)].into_iter().collect();
    switch.child.inherit_bus = true;
    let mut data = switching(switch);
    data.bus = "Music".into();
    let root = begin(&mut h, data);
    for label in [None, Some("stone")] {
        if let Some(label) = label {
            select(&mut h, root, label);
            h.tick();
        }
        let child = h.events.child(root).unwrap().unwrap();
        assert_eq!(h.events.parameter(child, "weight"), Some(0.75), "{label:?}");
        assert_eq!(h.events.instance(child).unwrap().bus(), "Music", "{label:?}");
        h.render(480);
        h.tick();
    }
}

#[test]
fn a_stinger_lands_on_its_sync_over_the_playing_segment() {
    for block in BLOCKS {
        let mut h = harness();
        silent(&mut h, "grass", 8 * SECOND);
        h.clip("hit", 480);
        define(&mut h, "hit", segment("hit"));
        let mut switch = container(Vec::new());
        switch.stingers = StingerTable {
            entries: vec![Stinger {
                trigger: "hit".into(),
                event: "hit".into(),
                sync: MusicSync::NextBeat,
                dont_repeat_seconds: 0.0,
            }],
        };
        let root = begin(&mut h, switching(switch));
        let mut output = render_to(&mut h, 9_600, block);
        h.events.post_trigger(root, "hit").unwrap();
        h.tick();
        output.extend(render_to(&mut h, BEAT + 1024, block));
        let first = output.iter().step_by(2).position(|sample| *sample != 0.0);
        assert_eq!(first, Some(BEAT as usize), "block {block}");
    }
}

#[test]
fn rendering_the_departure_and_the_arrival_allocates_nothing() {
    let mut h = harness();
    let data = over_a_bridge(&mut h, 0.0, 0.25);
    let root = begin(&mut h, data);
    render_to(&mut h, 9_600, 480);
    select(&mut h, root, "stone");
    h.tick();
    for boundary in [BEAT, 36_000] {
        render_to(&mut h, boundary - 480, 480);
        h.render(480 - 16);
        let mut output = [0.0; 128];
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            h.engine.render(&mut output, 64, 2, 48_000);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0), "{boundary}");
        h.engine.advance_clock(64);
        h.tick();
    }
}

#[test]
fn repeated_moves_stay_flat_and_return_their_memory() {
    let mut h = harness();
    h.clip("stone", 8 * SECOND);
    let memory = h.audio.memory().clone();
    let root = begin(&mut h, every_move(MusicSync::NextBeat));
    let hop = |h: &mut Harness, label: &str| {
        select(h, root, label);
        h.tick();
        let boundary = h.beat.clock_sample().next_multiple_of(BEAT) + BEAT;
        render_to(h, boundary, 480);
        settle(h);
        assert_eq!(child_name(h, root).as_deref(), Some(label));
    };
    for label in ["stone", "grass", "stone", "grass"] {
        hop(&mut h, label);
    }
    let reserved = memory.usage(None).reserved_bytes;
    for index in 0..200 {
        hop(&mut h, if index % 2 == 0 { "stone" } else { "grass" });
        assert_eq!(h.events.instances.len(), 2, "hop {index}");
        assert_eq!(retiring(&h, root), 0, "hop {index}");
        assert_eq!(memory.usage(None).reserved_bytes, reserved, "hop {index}");
    }
}
