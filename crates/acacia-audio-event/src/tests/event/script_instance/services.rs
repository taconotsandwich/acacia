//! The clock and the game syncs a script drives.

use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_clock::clock::dsp_clock::DspClockInternal as _;
use acacia_audio_clock::{AudioClock, AudioScheduledTime};

use crate::{AudioClockScriptExt, AudioSyncScriptExt};

use super::*;

/// A rig whose scripts reach the clock the engine renders on.
fn clock_rig() -> ScriptEventRig {
    let mut rig = ScriptEventRig::new();
    let clock = rig.engine.clock_handle();
    rig.harness.insert_resource(AudioClock::from_dsp(Arc::clone(&clock)));
    rig.harness.insert_resource(BeatClock::new(clock));
    rig
}

fn invalid<T: std::fmt::Debug>(result: Result<T, AudioError>) -> String {
    match result {
        Err(AudioError::InvalidEvent(message)) => message,
        other => panic!("not refused as an event: {other:?}"),
    }
}

#[test]
fn the_clock_reads_and_changes_tempo_meter_and_ticks() {
    let mut rig = clock_rig();
    rig.engine.clock_handle().advance(60_000);
    rig.harness.ctx(rig.node, |ctx| {
        assert_eq!(AudioClock::bpm(ctx).unwrap(), 120.0);
        assert_eq!(AudioClock::time_signature(ctx).unwrap(), (4, 4));
        assert_eq!(AudioClock::current_beat(ctx).unwrap(), 2.5);
        assert_eq!(AudioClock::current_bar(ctx).unwrap(), 1);

        AudioClock::set_time_signature(ctx, 2, 8).unwrap();
        assert_eq!(AudioClock::time_signature(ctx).unwrap(), (2, 8));
        assert_eq!(AudioClock::current_bar(ctx).unwrap(), 2);
        assert!(AudioClock::set_time_signature(ctx, 0, 4).is_err());
        assert!(AudioClock::set_time_signature(ctx, 4, 0).is_err());
        assert_eq!(AudioClock::time_signature(ctx).unwrap(), (2, 8));

        AudioClock::set_bpm(ctx, 60.0).unwrap();
        assert_eq!(AudioClock::bpm(ctx).unwrap(), 60.0);
        for bpm in [0.0, -1.0, f64::NAN, f64::INFINITY, 48_000.0 * 30.0 + 1.0] {
            assert!(AudioClock::set_bpm(ctx, bpm).is_err(), "{bpm}");
        }
        AudioClock::set_bpm(ctx, 48_000.0 * 30.0).unwrap();

        assert_eq!(AudioClock::ticks_per_quarter_note(ctx).unwrap(), 480);
        AudioClock::set_ticks_per_quarter_note(ctx, 96).unwrap();
        assert!(AudioClock::set_ticks_per_quarter_note(ctx, 0).is_err());
        assert_eq!(AudioClock::ticks_per_quarter_note(ctx).unwrap(), 96);
    });
}

#[test]
fn a_script_subscribes_grids_and_quantizes_on_them() {
    let mut rig = clock_rig();
    rig.engine.clock_handle().advance(1);
    rig.harness.ctx(rig.node, |ctx| {
        AudioClock::subscribe_subdivision(ctx, Quantization::NextEighthNote).unwrap();
        AudioClock::subscribe_subdivision(ctx, Quantization::NextBeat).unwrap();
        assert!(AudioClock::subscribe_subdivision(ctx, Quantization::Immediate).is_err());
        assert_eq!(
            AudioClock::subdivisions(ctx).unwrap(),
            [Quantization::NextBeat, Quantization::NextEighthNote]
        );
        AudioClock::unsubscribe_subdivision(ctx, Quantization::NextBeat).unwrap();
        assert_eq!(AudioClock::subdivisions(ctx).unwrap(), [Quantization::NextEighthNote]);

        assert_eq!(AudioClock::quantize_to(ctx, Quantization::NextBeat).unwrap(), 0.5);
        assert_eq!(AudioClock::quantize_to(ctx, Quantization::NextBar).unwrap(), 2.0);
        assert_eq!(AudioClock::dropped_notices(ctx).unwrap(), 0);
    });
}

#[test]
fn a_scheduled_beat_follows_the_tempo() {
    let mut rig = clock_rig();
    let (beat, grid) = rig.harness.ctx(rig.node, |ctx| {
        let beat = AudioClock::schedule_beat(ctx, 4.0).unwrap();
        let grid = AudioClock::schedule_quantized(ctx, Quantization::NextBar).unwrap();
        assert!(AudioClock::schedule_quantized(ctx, Quantization::Immediate).is_err());
        assert!(AudioClock::schedule_beat(ctx, -1.0).is_err());
        assert_eq!(beat.deadline_sample(), 96_000);
        AudioClock::set_bpm(ctx, 60.0).unwrap();
        (beat, grid)
    });
    assert!(!matches!(beat, AudioScheduledTime::DspSample(_)));
    rig.update_audio(16);
    assert_eq!(beat.deadline_sample(), 192_000);
    assert_eq!(grid.deadline_sample(), 0);
}

#[test]
fn the_output_latency_reads_the_audio_clock() {
    let mut rig = clock_rig();
    rig.engine.clock_handle().set_output_latency_frames(480);
    rig.harness.ctx(rig.node, |ctx| {
        assert_eq!(AudioClock::output_latency_frames(ctx).unwrap(), 480);
        assert_eq!(AudioClock::output_latency_seconds(ctx).unwrap(), 0.01);
    });
}

#[test]
fn a_world_without_audio_refuses_clock_and_sync_calls() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.ctx(node, |ctx| {
        let missing = "BeatClock resource is not installed";
        assert_eq!(invalid(AudioClock::bpm(ctx)), missing);
        assert_eq!(invalid(AudioClock::set_bpm(ctx, 90.0)), missing);
        assert_eq!(
            invalid(AudioClock::output_latency_frames(ctx)),
            "AudioClock resource is not installed"
        );
        assert_eq!(
            invalid(AudioClock::schedule_beat(ctx, 1.0)),
            "Audio resource is not installed"
        );
        let events = "AudioEvents resource is not installed";
        assert_eq!(invalid(AudioClock::dropped_notices(ctx)), events);
        assert_eq!(invalid(Audio::register_owner(ctx)), events);
        assert_eq!(invalid(Audio::get_state(ctx, "Mood")), events);
    });
}

fn owner_parameter() -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: "speed".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 10.0,
            default: 2.0,
        },
        flags: AudioEventParameterFlags::OWNER,
    }
}

#[test]
fn a_game_object_has_parameters_of_its_own() {
    let mut rig = ScriptEventRig::new();
    rig.register_clip("clips/tone", 48_000);
    let mut definition = single_event("sfx", "clips/tone");
    definition.parameters = vec![owner_parameter()];
    let event = rig.register_event("events/sfx", definition);
    rig.harness.ctx(rig.node, |ctx| {
        let asset = Assets::load::<AudioEvent>(ctx, event).unwrap();
        let instance = Audio::create_event(ctx, &asset).unwrap();
        Audio::set_owner_budget(ctx, 1).unwrap();
        let owner = Audio::register_owner(ctx).unwrap();
        assert!(Audio::register_owner(ctx).is_err());
        assert!(Audio::is_owner_live(ctx, owner).unwrap());

        Audio::set_event_owner(ctx, instance, owner).unwrap();
        Audio::set_owner_parameter(ctx, owner, "speed", 7.0).unwrap();
        assert_eq!(Audio::get_owner_parameter(ctx, owner, "speed").unwrap(), 7.0);
        assert_eq!(
            invalid(Audio::get_owner_parameter(ctx, owner, "none")),
            "unknown owner parameter"
        );
        Audio::clear_owner_parameter(ctx, owner, "speed").unwrap();

        Audio::release_owner(ctx, owner).unwrap();
        assert!(!Audio::is_owner_live(ctx, owner).unwrap());
        assert!(Audio::set_event_owner(ctx, instance, owner).is_err());
        assert!(Audio::set_event_owner(ctx, AudioEventInstance::default(), owner).is_err());
    });
}

#[test]
fn a_script_registers_state_groups_and_bus_bindings_as_documents() {
    let mut rig = ScriptEventRig::new();
    rig.harness.ctx(rig.node, |ctx| {
        let group = r#"{"name":"Mood","states":[{"name":"Calm"},{"name":"Tense"}],"default_state":"Calm"}"#;
        Audio::register_state_group(ctx, group).unwrap();
        assert_eq!(Audio::get_state(ctx, "Mood").unwrap(), "Calm");
        Audio::set_state(ctx, "Mood", "Tense").unwrap();
        assert_eq!(Audio::get_state(ctx, "Mood").unwrap(), "Tense");
        assert_eq!(Audio::get_state_error(ctx, "Mood").unwrap(), "");
        assert!(Audio::set_state(ctx, "Mood", "Lost").is_err());
        assert!(Audio::register_state_group(ctx, "{").is_err());
        Audio::unregister_state_group(ctx, "Mood").unwrap();
        for read in [Audio::get_state, Audio::get_state_error] {
            assert_eq!(invalid(read(ctx, "Mood")), "unknown audio state group");
        }

        assert!(Audio::set_bus_bindings(ctx, "[").is_err());
        Audio::set_bus_bindings(ctx, "{}").unwrap();
        assert_eq!(invalid(Audio::get_bus_binding_error(ctx, 0)), "unknown bus binding");
        assert_eq!(invalid(Audio::get_bus_meter_error(ctx, 0)), "unknown bus meter");
    });
}
