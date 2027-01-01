use super::*;
use crate::event::AudioMusicTriggerStatus;
use crate::live_update::AudioLiveEdit;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::AudioBankAsset;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventTransition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_event_model::{
    SelectionMode, playlist::MusicPlaylist, playlist::PlaylistItem, stinger::MusicSync, stinger::Stinger,
    stinger::StingerTable, tempo::SegmentCues, tempo::TimelineTempo,
};
use acacia_audio_mixer::event::AudioTransitionLatePolicy;

const BEAT: usize = 24_000;

fn stinger(sync: MusicSync, dont_repeat_seconds: f32) -> Stinger {
    Stinger {
        trigger: "hit".into(),
        event: "hit".into(),
        sync,
        dont_repeat_seconds,
    }
}

fn table(stinger: Stinger) -> StingerTable {
    StingerTable { entries: vec![stinger] }
}

/// A stinger of `frames` constant frames, so its first frame shows in the output.
fn hit_event(h: &mut Harness, frames: usize) -> AudioEventDefinition {
    h.clip("hit.clip", frames);
    let data = definition(Instrument::Single {
        clip: "hit.clip".into(),
    });
    define(h, "hit", data.clone());
    data
}

/// Music that plays silence, so only stingers reach the output.
fn quiet(h: &mut Harness, name: &str, frames: usize) -> AudioEventDefinition {
    let clip = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&clip);
    acacia_loader::engine::handle_set_loaded(
        &clip,
        AudioClip::buffered(
            vec![0.0; frames].into(),
            48_000,
            1,
            frames as u64,
            frames as f64 / 48_000.0,
        ),
    );
    let path = format!("{name}.clip");
    h.clips.insert(path.clone(), clip);
    let mut data = definition(Instrument::Single { clip: path });
    data.name = name.into();
    data
}

fn playlist_with(stingers: StingerTable, segments: &[&str]) -> AudioEventDefinition {
    definition(Instrument::Playlist(MusicPlaylist {
        root: PlaylistItem::Group {
            selection: SelectionMode::Sequential,
            children: segments
                .iter()
                .map(|event| PlaylistItem::Segment {
                    event: (*event).into(),
                    loop_count: 1,
                    weight: 1.0,
                })
                .collect(),
            loop_count: 1,
            weight: 1.0,
        },
        stingers,
        child: Default::default(),
    }))
}

/// The frames where sound starts after silence.
fn onsets(output: &[f32]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut sounding = false;
    for (frame, sample) in output.iter().step_by(2).enumerate() {
        if *sample != 0.0 && !sounding {
            starts.push(frame);
        }
        sounding = *sample != 0.0;
    }
    starts
}

/// Post `hit` at each frame given, then render on to `end`.
fn post_at(h: &mut Harness, id: AudioEventId, frames: &[usize], end: usize, block: usize) -> Vec<f32> {
    let mut output: Vec<f32> = Vec::new();
    for frame in frames {
        output.extend(render_for(h, frame - output.len() / 2, block));
        h.events.post_trigger(id, "hit").unwrap();
        h.tick();
    }
    output.extend(render_for(h, end - output.len() / 2, block));
    output
}

#[test]
fn a_stinger_lands_on_its_sync_at_any_block_size() {
    let cases = [
        (MusicSync::Immediate, 1024),
        (MusicSync::NextBeat, BEAT),
        (MusicSync::NextBar, 4 * BEAT),
        (MusicSync::NextCue { name: "cue".into() }, 36_000),
        (MusicSync::ExitCue, 60_000),
    ];
    for (sync, expected) in cases {
        for block in [64, 480, 1024] {
            let mut h = Harness::new(1024);
            hit_event(&mut h, 480);
            let mut music = quiet(&mut h, "music", 3 * 48_000);
            music.timeline.stingers = table(stinger(sync.clone(), 0.0));
            music.timeline.markers = vec![Marker {
                name: "cue".into(),
                position_seconds: 0.75,
            }];
            music.timeline.cues = Some(SegmentCues {
                entry_seconds: 0.0,
                exit_seconds: Some(1.25),
            });
            let id = begin(&mut h, music);
            let output = post_at(&mut h, id, &[1024], 100_000, block);
            assert_eq!(onsets(&output), [expected], "{sync:?} block {block}");
            assert_eq!(
                h.events.trigger_status(id, "hit").unwrap(),
                AudioMusicTriggerStatus {
                    pending: false,
                    last_start_sample: Some(expected as u64),
                    error: None,
                },
                "{sync:?} block {block}"
            );
        }
    }
}

#[test]
fn a_cue_behind_the_playhead_of_a_loop_lands_on_the_next_pass() {
    for block in [64, 480, 1024] {
        let mut h = Harness::new(1024);
        hit_event(&mut h, 480);
        let mut music = quiet(&mut h, "music", 3 * 48_000);
        music.timeline.stingers = table(stinger(MusicSync::NextCue { name: "cue".into() }, 0.0));
        music.timeline.markers = vec![Marker {
            name: "cue".into(),
            position_seconds: 0.25,
        }];
        music.timeline.loop_region = Some(acacia_audio_event_model::Region {
            name: "loop".into(),
            start: 0.0,
            end: 1.0,
        });
        let id = begin(&mut h, music);
        // Half a second in, the cue is the rest of the pass and a quarter more away.
        let output = post_at(&mut h, id, &[24_000], 100_000, block);
        assert_eq!(onsets(&output), [60_000], "block {block}");
    }
}

#[test]
fn a_stinger_follows_the_grid_and_cues_of_the_segment_playing() {
    let cases = [
        (MusicSync::NextBeat, 60_000),
        (MusicSync::NextCue { name: "cue".into() }, 36_000),
        (MusicSync::ExitCue, 108_000),
    ];
    for (sync, expected) in cases {
        for block in [64, 480, 1024] {
            let mut h = Harness::new(1024);
            hit_event(&mut h, 480);
            let a = quiet(&mut h, "a", 12_000);
            define(&mut h, "a", a);
            let mut b = quiet(&mut h, "b", 96_000);
            b.timeline.tempo = Some(TimelineTempo {
                bpm: 60.0,
                ..Default::default()
            });
            b.timeline.markers = vec![Marker {
                name: "cue".into(),
                position_seconds: 0.5,
            }];
            define(&mut h, "b", b);
            let id = begin(&mut h, playlist_with(table(stinger(sync.clone(), 0.0)), &["a", "b"]));
            let output = post_at(&mut h, id, &[14_000], 3 * 48_000, block);
            assert_eq!(onsets(&output), [expected], "{sync:?} block {block}");
        }
    }
}

#[test]
fn a_table_on_the_segment_playing_goes_before_the_one_above_it() {
    let mut h = Harness::new(1024);
    hit_event(&mut h, 480);
    let mut a = quiet(&mut h, "a", 2 * 48_000);
    a.timeline.stingers = table(stinger(MusicSync::NextBeat, 0.0));
    define(&mut h, "a", a);
    let id = begin(&mut h, playlist_with(table(stinger(MusicSync::NextBar, 0.0)), &["a"]));
    let output = post_at(&mut h, id, &[480], 48_000 + 480, 480);
    assert_eq!(onsets(&output), [BEAT]);
}

#[test]
fn a_stinger_will_not_repeat_inside_its_dont_repeat_time() {
    for block in [64, 480, 1024] {
        let mut h = Harness::new(1024);
        hit_event(&mut h, 480);
        let mut music = quiet(&mut h, "music", 3 * 48_000);
        music.timeline.stingers = table(stinger(MusicSync::NextBeat, 1.0));
        let id = begin(&mut h, music);
        // The second post would land half a second after the first start, and
        // the third exactly a second after it.
        let output = post_at(&mut h, id, &[1024, BEAT + 1024, 2 * BEAT + 1024], 5 * BEAT, block);
        assert_eq!(onsets(&output), [BEAT, 3 * BEAT], "block {block}");
        assert_eq!(
            h.events.trigger_status(id, "hit").unwrap().last_start_sample,
            Some(3 * BEAT as u64),
            "block {block}"
        );
    }
}

#[test]
fn posts_for_one_beat_start_one_stinger() {
    let mut h = Harness::new(1024);
    hit_event(&mut h, 480);
    let mut music = quiet(&mut h, "music", 3 * 48_000);
    music.timeline.stingers = table(stinger(MusicSync::NextBeat, 0.0));
    let id = begin(&mut h, music);
    let mut output = post_at(&mut h, id, &[480, 960], 1440, 480);
    assert_eq!(h.events.instances.len(), 2, "the music and one stinger");
    output.extend(post_at(&mut h, id, &[BEAT - 960], 2 * BEAT, 480));
    assert_eq!(onsets(&output), [BEAT, 2 * BEAT]);
}

#[test]
fn the_last_start_outlives_the_segment_it_played_over() {
    for on_segments in [false, true] {
        for block in [64, 480] {
            let mut h = Harness::new(1024);
            hit_event(&mut h, 480);
            let rule = table(stinger(MusicSync::NextBeat, 1.0));
            for name in ["a", "b", "c", "d", "e", "f", "g", "h"] {
                let mut data = quiet(&mut h, name, BEAT / 2);
                if on_segments {
                    data.timeline.stingers = rule.clone();
                }
                define(&mut h, name, data);
            }
            let root = if on_segments {
                StingerTable::default()
            } else {
                rule.clone()
            };
            let id = begin(&mut h, playlist_with(root, &["a", "b", "c", "d", "e", "f", "g", "h"]));
            let output = post_at(
                &mut h,
                id,
                &[1024, BEAT + 1024, 2 * BEAT + 1024],
                4 * BEAT - 1024,
                block,
            );
            assert_eq!(
                onsets(&output),
                [BEAT, 3 * BEAT],
                "on segments {on_segments} block {block}"
            );
        }
    }
}

#[test]
fn a_trigger_nothing_answers_is_refused() {
    let mut h = Harness::new(256);
    hit_event(&mut h, 480);
    let mut music = quiet(&mut h, "music", 48_000);
    music.timeline.stingers = table(stinger(MusicSync::NextBeat, 0.0));
    let id = h.events.create(Arc::new(music)).unwrap();
    let error = h.events.post_trigger(id, "hit").unwrap_err().to_string();
    assert!(error.contains("not playing"), "{error}");

    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let error = h.events.post_trigger(id, "nope").unwrap_err().to_string();
    assert!(error.contains("no stinger for trigger 'nope'"), "{error}");
    assert_eq!(
        h.events.trigger_status(id, "nope").unwrap(),
        AudioMusicTriggerStatus::default()
    );

    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    let error = h.events.post_trigger(id, "hit").unwrap_err().to_string();
    assert!(error.contains("not playing"), "{error}");
    h.tick();
    let unknown = AudioEventId::from_raw(h.events.next_id + 1);
    assert!(h.events.post_trigger(unknown, "hit").is_err());
    assert!(h.events.trigger_status(unknown, "hit").is_err());
}

#[test]
fn a_stinger_that_cannot_start_reports_and_the_music_goes_on() {
    let mut h = Harness::new(1024);
    let a = quiet(&mut h, "a", 2400);
    define(&mut h, "a", a);
    let b = quiet(&mut h, "b", 2 * BEAT);
    define(&mut h, "b", b);
    let rule = table(stinger(MusicSync::NextBeat, 0.0));
    let id = begin(&mut h, playlist_with(rule, &["a", "b"]));
    h.events.post_trigger(id, "hit").unwrap();
    h.tick();
    let status = h.events.trigger_status(id, "hit").unwrap();
    assert!(!status.pending);
    assert!(status.error.expect("reported").contains("hit"));
    assert!(h.events.instance(id).unwrap().error().is_none());

    advance(&mut h, 4800, 480);
    assert_eq!(child_name(&h, id).as_deref(), Some("b"));
    assert_eq!(h.events.state(id), EventState::Playing);

    // A later post tries again.
    hit_event(&mut h, 480);
    let output = post_at(&mut h, id, &[0], BEAT, 480);
    assert_eq!(onsets(&output), [BEAT - 4800]);
    assert_eq!(h.events.trigger_status(id, "hit").unwrap().error, None);
}

#[test]
fn a_stinger_of_its_own_music_is_refused_as_a_cycle() {
    let mut h = Harness::new(1024);
    let mut music = quiet(&mut h, "music", 2 * BEAT);
    let mut rule = stinger(MusicSync::Immediate, 0.0);
    rule.event = "music".into();
    music.timeline.stingers = table(rule);
    define(&mut h, "music", music);
    let id = h
        .events
        .create(Arc::clone(acacia_audio_event_model::engine::event_definition(
            &h.definitions["music"].get().unwrap(),
        )))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.events.post_trigger(id, "hit").unwrap();
    h.tick();
    let error = h.events.trigger_status(id, "hit").unwrap().error;
    assert!(error.expect("reported").contains("cycle"));
    assert_eq!(h.events.state(id), EventState::Playing);
}

#[test]
fn a_stinger_still_loading_plays_on_the_boundary_after_it_arrives() {
    let mut h = Harness::new(1024);
    let data = hit_event(&mut h, 480);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    h.definitions.insert("hit".into(), handle.clone());
    let mut music = quiet(&mut h, "music", 3 * 48_000);
    music.timeline.stingers = table(stinger(MusicSync::NextBeat, 0.0));
    let id = begin(&mut h, music);
    let mut output = post_at(&mut h, id, &[480], 30_000, 480);
    assert!(h.events.trigger_status(id, "hit").unwrap().pending);

    acacia_loader::engine::handle_set_loaded(&handle, data.into());
    output.extend(render_for(&mut h, BEAT, 480));
    assert_eq!(onsets(&output), [2 * BEAT]);
    assert!(!h.events.trigger_status(id, "hit").unwrap().pending);
}

#[test]
fn a_stinger_that_fails_to_load_reports() {
    let mut h = Harness::new(1024);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    h.definitions.insert("hit".into(), handle.clone());
    let mut music = quiet(&mut h, "music", 48_000);
    music.timeline.stingers = table(stinger(MusicSync::NextBeat, 0.0));
    let id = begin(&mut h, music);
    h.events.post_trigger(id, "hit").unwrap();
    h.tick();
    acacia_loader::engine::handle_set_missing(&handle);
    h.tick();
    let status = h.events.trigger_status(id, "hit").unwrap();
    assert!(!status.pending);
    assert!(status.error.expect("reported").contains("hit"));
    assert_eq!(h.events.state(id), EventState::Playing);
}

#[test]
fn stopping_the_music_takes_a_stinger_that_has_not_started() {
    for block in [64, 480] {
        let mut h = Harness::new(1024);
        hit_event(&mut h, 480);
        let mut music = quiet(&mut h, "music", 3 * 48_000);
        music.timeline.stingers = table(stinger(MusicSync::NextBar, 0.0));
        let id = begin(&mut h, music);
        let mut output = post_at(&mut h, id, &[480], 960, block);
        h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
        h.tick();
        output.extend(render_for(&mut h, 5 * BEAT, block));
        assert!(onsets(&output).is_empty(), "block {block}");
        assert_eq!(h.events.instances.len(), 1, "block {block}");
    }
}

#[test]
fn a_stinger_that_has_started_plays_out_after_the_music_stops() {
    let mut h = Harness::new(1024);
    hit_event(&mut h, 4800);
    let mut music = quiet(&mut h, "music", 3 * 48_000);
    music.timeline.stingers = table(stinger(MusicSync::NextBeat, 0.0));
    let id = begin(&mut h, music);
    let mut output = post_at(&mut h, id, &[480], BEAT + 480, 480);
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    output.extend(render_for(&mut h, BEAT, 480));
    assert_eq!(onsets(&output), [BEAT]);
    assert_ne!(output[(BEAT + 4799) * 2], 0.0, "cut short");
    assert_eq!(output[(BEAT + 4800) * 2], 0.0);
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn a_paused_event_holds_its_post_until_it_resumes() {
    let mut h = Harness::new(1024);
    hit_event(&mut h, 480);
    let mut music = quiet(&mut h, "music", 3 * 48_000);
    music.timeline.stingers = table(stinger(MusicSync::NextBeat, 0.0));
    let id = begin(&mut h, music);
    let mut output = render_for(&mut h, 480, 480);
    h.events.pause(id).unwrap();
    h.tick();
    h.events.post_trigger(id, "hit").unwrap();
    output.extend(render_for(&mut h, BEAT + 480, 480));
    assert!(h.events.trigger_status(id, "hit").unwrap().pending);
    assert!(onsets(&output).is_empty());

    h.events.resume(id).unwrap();
    output.extend(render_for(&mut h, BEAT, 480));
    assert_eq!(onsets(&output), [2 * BEAT]);
}

#[test]
fn a_held_destination_leaves_the_grid_to_its_source_until_it_takes_over() {
    for block in [64, 480] {
        let mut h = Harness::new(1024);
        hit_event(&mut h, 480);
        let cue = |seconds: f32| Marker {
            name: "cue".into(),
            position_seconds: seconds,
        };
        let mut next = quiet(&mut h, "next", 48_000);
        next.timeline.markers = vec![cue(0.1)];
        define(&mut h, "next", next);
        let mut source = quiet(&mut h, "source", 48_000);
        source.timeline.markers = vec![cue(0.25)];
        source.timeline.cues = Some(SegmentCues {
            entry_seconds: 0.0,
            exit_seconds: Some(0.5),
        });
        source.timeline.stingers = table(stinger(MusicSync::NextCue { name: "cue".into() }, 0.0));
        source.timeline.transitions = vec![EventTransition {
            name: "jump".into(),
            instrument: None,
            bridge_seconds: None,
            destination: TransitionDestination::Event {
                event: "next".into(),
                marker: None,
                offset_seconds: 0.0,
                sync: MusicSync::ExitCue,
            },
            source_region: None,
            conditions: Vec::new(),
            automatic: false,
            quantization: Quantization::Immediate,
            fade: AudioFade::IMMEDIATE,
            late_policy: AudioTransitionLatePolicy::default(),
        }];
        let id = begin(&mut h, source);
        let mut output = render_for(&mut h, 480, block);
        h.events.trigger_transition(id, "jump", None).unwrap();
        h.tick();
        output.extend(post_at(&mut h, id, &[0, BEAT], BEAT + 1024, block));
        output.extend(render_for(&mut h, BEAT, block));
        assert_eq!(onsets(&output), [12_000, BEAT + 4800], "block {block}");
    }
}

#[test]
fn an_idle_table_ticks_without_allocating() {
    let block = 480;
    let samples = 5 * 48_000;
    let idle = idle_ticks(block, samples);
    let mut h = Harness::new(1024);
    hit_event(&mut h, 480);
    let late = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&late);
    h.definitions.insert("late".into(), late);
    let mut music = quiet(&mut h, "music", 8 * 48_000);
    music.timeline.stingers = StingerTable {
        entries: vec![
            stinger(MusicSync::NextBeat, 0.0),
            Stinger {
                trigger: "late".into(),
                event: "late".into(),
                sync: MusicSync::NextBar,
                dont_repeat_seconds: 0.0,
            },
        ],
    };
    let id = begin(&mut h, music);
    h.events.post_trigger(id, "hit").unwrap();
    h.events.post_trigger(id, "late").unwrap();
    advance(&mut h, 48_000, block);
    assert!(h.events.trigger_status(id, "late").unwrap().pending);
    assert!(h.events.trigger_status(id, "hit").unwrap().last_start_sample.is_some());
    let mut worst = 0;
    while h.beat.clock_sample() < samples {
        h.render(block);
        let measured = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
        worst = worst.max(measured.allocations);
    }
    assert!(worst <= idle, "a tick made {worst} allocations, idle {idle}");
}

#[test]
fn a_bank_keeps_a_stinger_resident_for_the_music_that_may_play_it() {
    let mut h = Harness::new(1024);
    let banks = h.audio.banks().clone();
    let bank = banks.create("music").unwrap();
    let clip = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&clip);
    acacia_loader::engine::handle_set_loaded(&clip, AudioClip::buffered(vec![0.5; 480].into(), 48_000, 1, 480, 0.01));
    banks
        .insert(bank, "hit.clip", AudioBankAsset::try_from(&clip).unwrap())
        .unwrap();
    let event = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&event);
    acacia_loader::engine::handle_set_loaded(
        &event,
        acacia_audio_event_model::AudioEvent::from(definition(Instrument::Single {
            clip: clip.id().to_string(),
        })),
    );
    banks
        .insert(bank, "hit", AudioBankAsset::try_from(&event).unwrap())
        .unwrap();
    let mut rule = stinger(MusicSync::NextBeat, 0.0);
    rule.event = event.id().to_string();
    let mut music = quiet(&mut h, "music", 3 * 48_000);
    music.timeline.stingers = table(rule);
    let id = h.events.create(Arc::new(music)).unwrap();
    acacia_loader::engine::handle_set_missing(&clip);
    acacia_loader::engine::handle_set_missing(&event);
    h.events.start(id, Quantization::Immediate).unwrap();
    assert_eq!(banks.info(bank).unwrap().residency_leases, 1);
    banks.unload(bank).unwrap();
    h.tick();
    let output = post_at(&mut h, id, &[480], BEAT + 960, 480);
    assert_eq!(onsets(&output), [BEAT]);
    assert_eq!(h.events.trigger_status(id, "hit").unwrap().error, None);
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    render_for(&mut h, 960, 480);
    assert!(banks.info(bank).is_err());
}

#[test]
fn a_live_edit_posts_a_trigger() {
    let mut h = Harness::new(256);
    hit_event(&mut h, 480);
    let mut music = quiet(&mut h, "music", 48_000);
    music.timeline.stingers = table(stinger(MusicSync::NextBeat, 0.0));
    let id = begin(&mut h, music);
    let edit = |trigger: &str| -> AudioLiveEdit {
        serde_json::from_value(serde_json::json!({
            "operation": "music",
            "edit": { "operation": "post_trigger", "event": id.raw(), "trigger": trigger },
        }))
        .unwrap()
    };
    let mut context = crate::AudioLiveContext {
        audio: &mut h.audio,
        mixer: &mut h.mixer,
        events: Some(&mut h.events),
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    edit("hit").apply(&mut context).unwrap();
    let error = edit("nope").apply(&mut context).unwrap_err().to_string();
    assert!(error.contains("nope"), "{error}");
    assert!(h.events.trigger_status(id, "hit").unwrap().pending);
}
