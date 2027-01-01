use super::*;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::AudioBankAsset;
use acacia_audio_event_model::EventTransition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::SelectionMode;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_event_model::child_options::ChildOptions;
use acacia_audio_event_model::playlist::MusicPlaylist;
use acacia_audio_event_model::playlist::PlaylistItem;
use acacia_audio_event_model::stinger::MusicSync;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::{event::parameter::AudioEventParameterFlags, event::parameter::ParameterKind};

fn two_segments() -> PlaylistItem {
    group(SelectionMode::Sequential, vec![segment("a", 1), segment("b", 1)], 1)
}

fn error_of(h: &Harness, id: AudioEventId) -> String {
    h.events
        .instance(id)
        .unwrap()
        .error()
        .expect("reported error")
        .to_owned()
}

#[test]
fn stopping_the_playlist_takes_a_held_segment_with_it() {
    for block in [64, 480] {
        let mut h = Harness::new(1024);
        ramp_segment(&mut h, "a", SEGMENT);
        ramp_segment(&mut h, "b", SEGMENT);
        let id = begin(&mut h, playlist_of(two_segments()));
        render_for(&mut h, 960, block);
        assert_eq!(h.events.instances.len(), 3, "the event, a and the held b");

        h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
        for _ in 0..4 {
            h.tick();
            h.render(block);
        }
        h.tick();
        assert_eq!(h.events.state(id), EventState::Stopped, "block {block}");
        assert_eq!(h.events.instances.len(), 1, "block {block}");
        let tail = h.render(SEGMENT);
        assert!(tail.iter().all(|sample| *sample == 0.0), "block {block}");
    }
}

#[test]
fn a_missing_first_segment_stops_the_playlist_with_the_reason() {
    let mut h = Harness::new(256);
    let id = begin(&mut h, playlist_of(two_segments()));
    h.render(480);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    let error = error_of(&h, id);
    assert!(error.contains("segment 'a'"), "unexpected error: {error}");
}

#[test]
fn a_missing_next_segment_reports_and_the_playing_one_finishes() {
    let gone = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&gone);
    acacia_loader::engine::handle_set_missing(&gone);
    for handle in [None, Some(gone)] {
        let mut h = Harness::new(256);
        ramp_segment(&mut h, "a", SEGMENT);
        if let Some(handle) = handle {
            h.definitions.insert("b".into(), handle);
        }
        let id = begin(&mut h, playlist_of(two_segments()));
        render_for(&mut h, 960, 480);
        let error = error_of(&h, id);
        assert!(error.contains("segment 'b'"), "unexpected error: {error}");
        assert_eq!(h.events.state(id), EventState::Playing);

        let output = render_for(&mut h, SEGMENT, 480);
        assert!(output[..2 * (SEGMENT - 960 - 960)].iter().any(|s| *s > 0.1));
        assert_eq!(h.events.state(id), EventState::Stopped);
        assert_eq!(h.events.instances.len(), 1);
        assert!(error_of(&h, id).contains("segment 'b'"));
    }
}

#[test]
fn a_failing_segment_ends_the_playlist_instead_of_skipping_on() {
    let mut h = Harness::new(256);
    ramp_segment(&mut h, "a", SEGMENT);
    let mut b = definition(Instrument::Single {
        clip: "no such clip".into(),
    });
    b.name = "b".into();
    define(&mut h, "b", b);
    let root = group(SelectionMode::Sequential, vec![segment("a", 1), segment("b", 0)], 0);
    let id = begin(&mut h, playlist_of(root));
    render_for(&mut h, 2 * SEGMENT, 480);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(h.events.instance(id).unwrap().error().is_some());
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn a_segment_that_loads_late_moves_its_boundary_and_still_plays() {
    let mut h = Harness::new(256);
    ramp_segment(&mut h, "a", SEGMENT);
    let clip = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&clip);
    h.clips.insert("b.clip".into(), clip.clone());
    let mut b = definition(Instrument::Single { clip: "b.clip".into() });
    b.name = "b".into();
    define(&mut h, "b", b);
    let id = begin(&mut h, playlist_of(two_segments()));
    // Past the end of `a`. `b` has nothing to start with yet.
    render_for(&mut h, 2 * SEGMENT, 480);
    assert_eq!(h.events.state(id), EventState::Playing);
    assert!(h.events.instance(id).unwrap().error().is_none());

    acacia_loader::engine::handle_set_loaded(
        &clip,
        AudioClip::buffered(
            vec![0.5; SEGMENT].into(),
            48_000,
            1,
            SEGMENT as u64,
            SEGMENT as f64 / 48_000.0,
        ),
    );
    h.tick();
    assert_eq!(child_name(&h, id).as_deref(), Some("b"));
    let output = render_for(&mut h, 480, 480);
    assert!(output.iter().any(|sample| *sample > 0.1), "b is silent");
    render_for(&mut h, 2 * SEGMENT, 480);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn key_off_finishes_the_playing_segment_and_starts_nothing_more() {
    let mut h = Harness::new(1024);
    h.clip("a.clip", 3 * 48_000);
    let mut a = definition(Instrument::Single { clip: "a.clip".into() });
    a.name = "a".into();
    define(&mut h, "a", a);
    ramp_segment(&mut h, "b", SEGMENT);
    let root = group(SelectionMode::Sequential, vec![segment("a", 1), segment("b", 0)], 0);
    let id = begin(&mut h, playlist_of(root));
    render_for(&mut h, 960, 480);
    h.events.key_off(id).unwrap();
    assert_eq!(
        played(&mut h, id, 480, 4 * 48_000),
        names(&["a"]),
        "nothing follows the key-off"
    );
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn a_paused_playlist_starts_nothing_and_goes_on_when_resumed() {
    let mut h = Harness::new(1024);
    ramp_segment(&mut h, "a", 2 * 48_000);
    ramp_segment(&mut h, "b", SEGMENT);
    let id = begin(&mut h, playlist_of(two_segments()));
    render_for(&mut h, 480, 480);
    h.events.pause(id).unwrap();
    h.tick();
    let count = h.events.instances.len();
    let output = render_for(&mut h, 3 * 48_000, 480);
    assert_eq!(h.events.instances.len(), count, "started while paused");
    assert!(output[960..].iter().all(|sample| *sample == 0.0));

    h.events.resume(id).unwrap();
    assert_eq!(
        played(&mut h, id, 480, 8 * 48_000),
        names(&["a", "b"]),
        "the playlist goes on from where it was"
    );
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn a_segment_nesting_its_own_playlist_is_refused_by_name() {
    let mut h = Harness::new(1024);
    ramp_segment(&mut h, "a", SEGMENT);
    let data = playlist_of(two_segments());
    define(&mut h, "b", data);
    let handle = h.definitions["b"].clone();
    let id = h
        .events
        .create(Arc::clone(acacia_audio_event_model::engine::event_definition(
            &handle.get().unwrap(),
        )))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    render_for(&mut h, 960, 480);
    let error = error_of(&h, id);
    assert!(
        error.contains("cycle"),
        "a playlist under itself must not start: {error}"
    );
    render_for(&mut h, 2 * SEGMENT, 480);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn child_options_reach_every_segment() {
    let mut h = Harness::new(1024);
    let parameter = |name: &str| AudioEventParameterInfo {
        name: name.into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.5,
        },
        flags: AudioEventParameterFlags::empty(),
    };
    for name in ["a", "b"] {
        let mut data = ramp_segment(&mut h, name, SEGMENT);
        data.parameters.push(parameter("shared"));
        data.parameters.push(parameter("fixed"));
        define(&mut h, name, data);
    }
    let mut data = definition(Instrument::Playlist(MusicPlaylist {
        root: two_segments(),
        stingers: Default::default(),
        child: ChildOptions {
            parameters: [("fixed".to_owned(), 0.25)].into_iter().collect(),
            inherit_parameters: true,
            inherit_bus: true,
        },
    }));
    data.parameters.push(parameter("shared"));
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.set_parameter(id, "shared", 0.75).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    for name in ["a", "b"] {
        h.tick();
        let child = h.events.child(id).unwrap().unwrap();
        assert_eq!(child_name(&h, id).as_deref(), Some(name));
        assert_eq!(h.events.parameter(child, "shared"), Some(0.75), "{name}");
        assert_eq!(h.events.parameter(child, "fixed"), Some(0.25), "{name}");
        let instance = h.events.instance(child).unwrap();
        assert_eq!(instance.bus(), h.events.instance(id).unwrap().bus());
        render_for(&mut h, SEGMENT, 480);
    }
}

#[test]
fn a_bank_keeps_every_segment_of_a_playlist_resident() {
    let mut h = Harness::new(1024);
    let banks = h.audio.banks().clone();
    let bank = banks.create("music").unwrap();
    let mut segments = Vec::new();
    let mut handles = Vec::new();
    for name in ["a", "b"] {
        let clip = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&clip);
        acacia_loader::engine::handle_set_loaded(
            &clip,
            AudioClip::buffered(
                vec![0.5; SEGMENT].into(),
                48_000,
                1,
                SEGMENT as u64,
                SEGMENT as f64 / 48_000.0,
            ),
        );
        banks
            .insert(bank, &format!("{name}.clip"), AudioBankAsset::try_from(&clip).unwrap())
            .unwrap();
        let mut data = definition(Instrument::Single {
            clip: clip.id().to_string(),
        });
        data.name = name.into();
        let event = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&event);
        acacia_loader::engine::handle_set_loaded(&event, acacia_audio_event_model::AudioEvent::from(data));
        banks
            .insert(bank, name, AudioBankAsset::try_from(&event).unwrap())
            .unwrap();
        segments.push(segment(&event.id().to_string(), 1));
        handles.push((clip, event));
    }
    let root = group(SelectionMode::Sequential, segments, 1);
    let id = h.events.create(Arc::new(playlist_of(root))).unwrap();
    for (clip, event) in &handles {
        acacia_loader::engine::handle_set_missing(clip);
        acacia_loader::engine::handle_set_missing(event);
    }
    h.events.start(id, Quantization::Immediate).unwrap();
    assert_eq!(banks.info(bank).unwrap().residency_leases, 1);
    banks.unload(bank).unwrap();
    h.tick();
    assert_eq!(
        played(&mut h, id, 480, 4 * 48_000),
        names(&["a", "b"]),
        "an unloading bank still plays the second segment"
    );
    assert!(h.events.instance(id).unwrap().error().is_none());
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(banks.info(bank).is_err());
    assert_eq!(banks.memory().samples().pcm_bytes, 0);
}

#[test]
fn a_source_jumps_into_a_playlist_on_its_exit_cue_and_the_playlist_goes_on() {
    for block in [64, 480] {
        let mut h = Harness::new(1024);
        ramp_segment(&mut h, "a", SEGMENT);
        ramp_segment(&mut h, "b", SEGMENT);
        define(&mut h, "music", playlist_of(two_segments()));
        h.clip("source", 2 * SEGMENT);
        let mut source = definition(Instrument::Single { clip: "source".into() });
        source.timeline.transitions = vec![EventTransition {
            name: "jump".into(),
            instrument: None,
            bridge_seconds: None,
            destination: TransitionDestination::Event {
                event: "music".into(),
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
        let lead = render_for(&mut h, 480, block);
        h.events.trigger_transition(id, "jump", None).unwrap();
        h.tick();
        let rest = render_for(&mut h, 2 * SEGMENT + 2 * SEGMENT + 960, block);
        let output: Vec<f32> = lead.into_iter().chain(rest).collect();
        let gain = output[960] / 0.5;
        assert!(gain > 0.1, "block {block}: the source is silent");
        assert_frames(
            &output,
            gain,
            &[(2 * SEGMENT, 0, SEGMENT), (3 * SEGMENT, 0, SEGMENT)],
            &format!("block {block}"),
        );
        assert_eq!(h.events.state(id), EventState::Stopped, "block {block}");
        assert_eq!(h.events.instances.len(), 1, "block {block}");
    }
}

#[test]
fn a_segment_without_a_clip_timeline_hands_over_when_it_ends() {
    for block in [64, 480] {
        let mut h = Harness::new(1024);
        ramp_segment(&mut h, "tone", SEGMENT);
        let mut a = definition(Instrument::Nested {
            event: "tone".into(),
            parameters: Default::default(),
            inherit_parameters: false,
            inherit_bus: false,
        });
        a.name = "a".into();
        define(&mut h, "a", a);
        ramp_segment(&mut h, "b", SEGMENT);
        let id = begin(&mut h, playlist_of(two_segments()));
        assert_eq!(played(&mut h, id, block, 48_000), names(&["a", "b"]), "block {block}");
        assert_eq!(h.events.state(id), EventState::Stopped, "block {block}");
        assert_eq!(h.events.instances.len(), 1, "block {block}");
        assert!(h.events.instance(id).unwrap().error().is_none());
    }
}

#[test]
fn a_nested_parent_stays_until_its_playlist_has_played_out() {
    let mut h = Harness::new(1024);
    ramp_segment(&mut h, "a", SEGMENT);
    ramp_segment(&mut h, "b", SEGMENT);
    let mut music = playlist_of(two_segments());
    music.name = "music".into();
    define(&mut h, "music", music);
    let id = begin(
        &mut h,
        definition(Instrument::Nested {
            event: "music".into(),
            parameters: Default::default(),
            inherit_parameters: false,
            inherit_bus: false,
        }),
    );
    let output = render_for(&mut h, 2 * SEGMENT - 480, 480);
    let gain = output[(SEGMENT + SEGMENT / 2) * 2] / 0.5;
    assert!(gain > 0.1, "the second segment is silent");
    assert_eq!(h.events.state(id), EventState::Playing);
    render_for(&mut h, 960, 480);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
}
