use acacia_audio_core::AudioMemory;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::bus_bindings::AudioBusBindings;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::state::options::AudioPlayOptions;

use super::*;
use crate::live_update::AudioLiveEdit;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn level(flags: AudioEventParameterFlags) -> AudioEventParameterInfo {
    continuous("level", flags, 1.0)
}

fn unit_curve(target: AutomationTarget) -> Automation {
    Automation::new("level", target, vec![(0.0, 0.0), (1.0, 1.0)]).unwrap()
}

pub(super) fn volume_of(bus: &str) -> AutomationTarget {
    AutomationTarget::BusVolume { bus: bus.into() }
}

fn table(bindings: Vec<Automation>) -> AudioBusBindings {
    AudioBusBindings {
        parameters: vec![level(AudioEventParameterFlags::GLOBAL)],
        bindings,
        ..Default::default()
    }
}

pub(super) fn play_on(h: &mut Harness, bus: &str) {
    let bus = h.mixer.find_bus(bus).unwrap();
    h.audio
        .play(
            &constant_audio(480_000),
            &AudioPlayOptions {
                bus,
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
}

/// Output once the bus ramp has finished.
fn settled(h: &mut Harness) -> f32 {
    *h.render(1024).last().unwrap()
}

/// Commands the next game frame sends.
pub(super) fn sent_by_tick(h: &mut Harness) -> usize {
    h.drain();
    h.tick();
    h.receiver.len()
}

#[test]
fn owner_and_local_parameters_are_rejected() {
    let mut h = Harness::new();
    for flags in [AudioEventParameterFlags::OWNER, AudioEventParameterFlags::empty()] {
        let rejected = AudioBusBindings {
            parameters: vec![level(flags)],
            bindings: vec![unit_curve(volume_of("SFX"))],
            ..Default::default()
        };
        let error = h
            .events
            .set_audio_bus_bindings(rejected.clone())
            .unwrap_err()
            .to_string();
        assert!(error.contains("must read a global parameter"), "{error}");
        assert!(rejected.validate().is_err());
    }
    assert_eq!(h.events.global_parameter("level"), None);
    assert_eq!(*h.events.audio_bus_bindings(), AudioBusBindings::default());
}

#[test]
fn a_name_held_with_owner_scope_by_an_event_conflicts() {
    let mut h = Harness::new();
    let definition = gain_event(AudioEventParameterFlags::OWNER);
    h.events.create(Arc::clone(&definition)).unwrap();
    let error = h
        .events
        .set_audio_bus_bindings(AudioBusBindings {
            parameters: vec![continuous("gain", AudioEventParameterFlags::GLOBAL, 1.0)],
            bindings: Vec::new(),
            ..Default::default()
        })
        .unwrap_err();
    assert!(error.to_string().contains("conflicting"), "{error}");
}

#[test]
fn an_event_shares_a_matching_table_parameter_and_conflicts_otherwise() {
    let mut h = Harness::new();
    h.events
        .set_audio_bus_bindings(AudioBusBindings {
            parameters: vec![continuous("gain", AudioEventParameterFlags::GLOBAL, 1.0)],
            bindings: Vec::new(),
            ..Default::default()
        })
        .unwrap();
    h.events.set_global_parameter("gain", 0.25).unwrap();
    let id = h.events.create(gain_event(AudioEventParameterFlags::GLOBAL)).unwrap();
    assert_eq!(h.events.parameter(id, "gain"), Some(0.25));
    assert!(h.events.create(gain_event(AudioEventParameterFlags::OWNER)).is_err());
}

#[test]
fn bad_rows_are_rejected_by_name() {
    let send = |bus: &str, target: &str| AutomationTarget::BusSendLevel {
        bus: bus.into(),
        target_bus: target.into(),
    };
    let effect = AutomationTarget::BusEffectParam {
        bus: String::new(),
        slot: 0,
        index: 0,
    };
    for (bindings, expected) in [
        (vec![unit_curve(volume_of(""))], "bindings[0].target.bus"),
        (vec![unit_curve(effect)], "bindings[0].target.bus"),
        (vec![unit_curve(send("SFX", ""))], "bindings[0].target.bus"),
        (vec![unit_curve(send("", "SFX"))], "bindings[0].target.bus"),
        (vec![unit_curve(send("SFX", "SFX"))], "bindings[0].target.target_bus"),
        (vec![unit_curve(AutomationTarget::Volume)], "bindings[0].target.kind"),
        (
            vec![unit_curve(volume_of("SFX")), unit_curve(volume_of("SFX"))],
            "already writes",
        ),
        (
            vec![Automation::new("unknown", volume_of("SFX"), vec![(0.0, 0.0), (1.0, 1.0)]).unwrap()],
            "unknown parameter 'unknown'",
        ),
    ] {
        let error = table(bindings).validate().unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
    let doubled = AudioBusBindings {
        parameters: vec![
            level(AudioEventParameterFlags::GLOBAL),
            level(AudioEventParameterFlags::GLOBAL),
        ],
        bindings: Vec::new(),
        ..Default::default()
    };
    let error = doubled.validate().unwrap_err().to_string();
    assert!(error.contains("declared twice"), "{error}");
    let both = AudioBusBindings {
        parameters: vec![level(
            AudioEventParameterFlags::GLOBAL | AudioEventParameterFlags::OWNER,
        )],
        bindings: Vec::new(),
        ..Default::default()
    };
    assert!(both.validate().is_err());
}

#[test]
fn the_table_round_trips_and_defaults_empty() {
    let mut shaped = unit_curve(AutomationTarget::BusEffectParam {
        bus: "SFX".into(),
        slot: 1,
        index: 2,
    });
    shaped.shape = CurveShape::SCurve;
    let bindings = table(vec![shaped, unit_curve(volume_of("SFX"))]);
    let text = serde_json::to_string(&bindings).unwrap();
    assert_eq!(serde_json::from_str::<AudioBusBindings>(&text).unwrap(), bindings);
    assert_eq!(
        serde_json::from_str::<AudioBusBindings>("{}").unwrap(),
        AudioBusBindings::default()
    );
}

#[test]
fn rendered_gain_follows_the_parameter_with_no_event_playing() {
    let mut h = Harness::new();
    play_on(&mut h, "SFX");
    h.events
        .set_audio_bus_bindings(table(vec![unit_curve(volume_of("SFX"))]))
        .unwrap();
    h.tick();
    let unity = settled(&mut h);
    assert!(unity > 0.0);
    for value in [0.25, 0.5, 1.0, 0.0] {
        h.events.set_global_parameter("level", value).unwrap();
        h.tick();
        assert!(close(settled(&mut h) / unity, value), "ratio at parameter {value}");
    }
}

#[test]
fn the_curve_shape_reaches_the_bus() {
    let mut h = Harness::new();
    let mut curve = unit_curve(volume_of("SFX"));
    curve.shape = CurveShape::Exponential;
    h.events.set_audio_bus_bindings(table(vec![curve])).unwrap();
    h.events.set_global_parameter("level", 0.5).unwrap();
    h.tick();
    let bus = h.mixer.find_bus("SFX").unwrap();
    assert_eq!(
        h.mixer.bus_volume(bus),
        Some(CurveShape::Exponential.sample(0.5) as f32)
    );
}

#[test]
fn a_fader_move_has_no_step() {
    let mut h = Harness::new();
    play_on(&mut h, "SFX");
    h.events
        .set_audio_bus_bindings(table(vec![unit_curve(volume_of("SFX"))]))
        .unwrap();
    h.tick();
    settled(&mut h);
    h.events.set_global_parameter("level", 0.0).unwrap();
    h.tick();
    let output = h.render(2048);
    let left: Vec<f32> = output.as_chunks::<2>().0.iter().map(|frame| frame[0]).collect();
    let largest = left
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max);
    assert!(left[0] > 0.0 && *left.last().unwrap() == 0.0);
    assert!(largest < left[0] / 100.0, "step of {largest}");
}

#[test]
fn a_value_already_applied_sends_no_command() {
    let mut h = Harness::new();
    let gain = AudioEffectConfig::Gain { gain_db: 0.0 };
    let master = h.mixer.find_bus("Master").unwrap();
    h.mixer.set_effect(master, 0, Some(&gain)).unwrap();
    let send = AutomationTarget::BusSendLevel {
        bus: "SFX".into(),
        target_bus: "Music".into(),
    };
    let effect = AutomationTarget::BusEffectParam {
        bus: "Master".into(),
        slot: 0,
        index: 0,
    };
    // The effect's range ends at -80 dB, so low parameter values clamp.
    let effect = Automation::new("level", effect, vec![(0.0, -500.0), (1.0, -1.0)]).unwrap();
    h.events
        .set_audio_bus_bindings(table(vec![unit_curve(volume_of("SFX")), unit_curve(send), effect]))
        .unwrap();

    // The bus already sits at the curve's 1.0, so the first frame writes the send
    // and the effect only, and idle frames write nothing.
    assert_eq!(sent_by_tick(&mut h), 2);
    for _ in 0..16 {
        assert_eq!(sent_by_tick(&mut h), 0);
    }

    // A change writes each target once. At zero the send leaves the mixer, the
    // effect sits on the end of its range, and neither costs an idle command.
    h.events.set_global_parameter("level", 0.0).unwrap();
    assert_eq!(sent_by_tick(&mut h), 3);
    for _ in 0..16 {
        assert_eq!(sent_by_tick(&mut h), 0);
    }
    let sfx = h.mixer.find_bus("SFX").unwrap();
    let music = h.mixer.find_bus("Music").unwrap();
    assert_eq!(h.mixer.get_send(sfx, music), None);

    // Another clamped value changes nothing the effect would hear.
    let only_effect = table(vec![
        Automation::new(
            "level",
            AutomationTarget::BusEffectParam {
                bus: "Master".into(),
                slot: 0,
                index: 0,
            },
            vec![(0.0, -500.0), (1.0, -400.0)],
        )
        .unwrap(),
    ]);
    h.events.set_audio_bus_bindings(only_effect).unwrap();
    h.events.set_global_parameter("level", 0.5).unwrap();
    assert_eq!(sent_by_tick(&mut h), 0);

    // A write from elsewhere is corrected once, since the binding owns the target.
    h.events
        .set_audio_bus_bindings(table(vec![unit_curve(volume_of("SFX"))]))
        .unwrap();
    assert_eq!(sent_by_tick(&mut h), 1);
    h.mixer.set_bus_volume(sfx, 0.125, AudioFade::IMMEDIATE).unwrap();
    assert_eq!(sent_by_tick(&mut h), 1);
    assert_eq!(h.mixer.bus_volume(sfx), Some(0.5));
    assert_eq!(sent_by_tick(&mut h), 0);
}

#[test]
fn send_level_follows_and_keeps_its_tap_through_zero() {
    let mut h = Harness::new();
    let sfx = h.mixer.find_bus("SFX").unwrap();
    let music = h.mixer.find_bus("Music").unwrap();
    h.mixer.set_send(sfx, music, 1.0, AudioSendTap::PreFader).unwrap();
    play_on(&mut h, "SFX");
    h.events
        .set_audio_bus_bindings(table(vec![unit_curve(AutomationTarget::BusSendLevel {
            bus: "SFX".into(),
            target_bus: "Music".into(),
        })]))
        .unwrap();
    h.events.set_global_parameter("level", 0.0).unwrap();
    h.tick();
    assert_eq!(h.mixer.get_send(sfx, music), None);
    let dry = settled(&mut h);
    assert!(dry > 0.0);

    h.events.set_global_parameter("level", 0.5).unwrap();
    h.tick();
    assert_eq!(h.mixer.get_send(sfx, music), Some((0.5, AudioSendTap::PreFader)));
    assert!(close(settled(&mut h) / dry, 1.5));
}

#[test]
fn effect_parameter_follows_the_curve() {
    let mut h = Harness::new();
    let gain = AudioEffectConfig::Gain { gain_db: 0.0 };
    let sfx = h.mixer.find_bus("SFX").unwrap();
    h.mixer.set_effect(sfx, 0, Some(&gain)).unwrap();
    play_on(&mut h, "SFX");
    h.tick();
    let unity = settled(&mut h);
    h.events
        .set_audio_bus_bindings(table(vec![
            Automation::new(
                "level",
                AutomationTarget::BusEffectParam {
                    bus: "SFX".into(),
                    slot: 0,
                    index: 0,
                },
                vec![(0.0, -12.0412), (1.0, 0.0)],
            )
            .unwrap(),
        ]))
        .unwrap();
    h.events.set_global_parameter("level", 0.5).unwrap();
    h.tick();
    h.render(4096);
    let ratio = settled(&mut h) / unity;
    assert!((ratio - 0.5).abs() < 1e-3, "{ratio}");
}

#[test]
fn an_unreachable_target_reports_and_retries() {
    let mut h = Harness::new();
    let effect = AutomationTarget::BusEffectParam {
        bus: "SFX".into(),
        slot: 3,
        index: 0,
    };
    h.events
        .set_audio_bus_bindings(table(vec![
            unit_curve(volume_of("Nowhere")),
            unit_curve(effect),
            unit_curve(volume_of("UI")),
        ]))
        .unwrap();
    h.events.set_global_parameter("level", 0.5).unwrap();
    assert_eq!(sent_by_tick(&mut h), 1);
    let missing = h.events.audio_bus_binding_error(0).unwrap().unwrap();
    assert!(missing.contains("Nowhere"), "{missing}");
    let empty = h.events.audio_bus_binding_error(1).unwrap().unwrap();
    assert!(empty.contains("slot is empty"), "{empty}");
    assert_eq!(h.events.audio_bus_binding_error(2), Some(None));
    assert_eq!(h.events.audio_bus_binding_error(3), None);
    let ui = h.mixer.find_bus("UI").unwrap();
    assert_eq!(h.mixer.bus_volume(ui), Some(0.5));

    let sfx = h.mixer.find_bus("SFX").unwrap();
    let gain = AudioEffectConfig::Gain { gain_db: 0.0 };
    h.mixer.set_effect(sfx, 3, Some(&gain)).unwrap();
    h.tick();
    assert_eq!(h.events.audio_bus_binding_error(1), Some(None));
}

#[test]
fn a_replaced_table_stops_writing_and_the_bus_keeps_its_value() {
    let mut h = Harness::new();
    h.events
        .set_audio_bus_bindings(table(vec![unit_curve(volume_of("SFX"))]))
        .unwrap();
    h.events.set_global_parameter("level", 0.5).unwrap();
    h.tick();
    h.events
        .set_audio_bus_bindings(table(vec![unit_curve(volume_of("UI"))]))
        .unwrap();
    h.events.set_global_parameter("level", 0.25).unwrap();
    h.tick();
    let sfx = h.mixer.find_bus("SFX").unwrap();
    let ui = h.mixer.find_bus("UI").unwrap();
    assert_eq!(h.mixer.bus_volume(sfx), Some(0.5));
    assert_eq!(h.mixer.bus_volume(ui), Some(0.25));
}

#[test]
fn replay_matches_the_bound_render() {
    let mut h = Harness::new();
    play_on(&mut h, "SFX");
    let gain = AudioEffectConfig::Gain { gain_db: 0.0 };
    let sfx = h.mixer.find_bus("SFX").unwrap();
    h.mixer.set_effect(sfx, 0, Some(&gain)).unwrap();
    let capture = h.audio.capture_commands(Default::default()).unwrap();
    h.events
        .set_audio_bus_bindings(table(vec![
            unit_curve(volume_of("SFX")),
            unit_curve(AutomationTarget::BusSendLevel {
                bus: "SFX".into(),
                target_bus: "Music".into(),
            }),
            Automation::new(
                "level",
                AutomationTarget::BusEffectParam {
                    bus: "SFX".into(),
                    slot: 0,
                    index: 0,
                },
                vec![(0.0, -12.0), (1.0, 0.0)],
            )
            .unwrap(),
        ]))
        .unwrap();
    h.tick();
    let mut expected = h.render(256);
    for value in [0.25, 0.75, 0.0, 1.0] {
        h.events.set_global_parameter("level", value).unwrap();
        h.tick();
        expected.extend(h.render(1024));
    }
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(expected.iter().any(|sample| sample.abs() > 0.01));
    drop(h);

    let mut replay = AudioCommandReplay::new(log, &AudioMemory::default()).unwrap();
    let mut samples = Vec::new();
    while !replay.is_finished() {
        let mut block = vec![0.0; 37 * usize::from(replay.channels())];
        let frames = replay.render(&mut block).unwrap();
        samples.extend_from_slice(&block[..frames * usize::from(replay.channels())]);
    }
    assert_eq!(samples, expected);
}

#[test]
fn a_bound_fader_move_costs_the_callback_no_allocation() {
    let mut h = Harness::new();
    play_on(&mut h, "SFX");
    h.events
        .set_audio_bus_bindings(table(vec![unit_curve(volume_of("SFX"))]))
        .unwrap();
    h.tick();
    h.render(256);
    let mut output = [0.0; 512];
    let idle = measure_memory_operations(|| {
        h.engine.render(&mut output, 256, 2, 48_000);
    });
    h.events.set_global_parameter("level", 0.25).unwrap();
    h.tick();
    h.drain();
    let moving = measure_memory_operations(|| {
        h.engine.render(&mut output, 256, 2, 48_000);
    });
    assert_eq!(moving.allocations, idle.allocations);
    assert_eq!(moving.deallocations, idle.deallocations);
    assert_eq!(moving.allocations, 0);
}

#[test]
fn inspection_lists_bindings_and_live_edits_reach_them() {
    let mut h = Harness::new();
    let edit: AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "sync",
        "edit": {
            "operation": "set_bus_bindings",
            "bindings": table(vec![unit_curve(volume_of("Nowhere"))]),
        },
    }))
    .unwrap();
    let mut context = crate::AudioLiveContext {
        audio: &mut h.audio,
        mixer: &mut h.mixer,
        events: Some(&mut h.events),
        beat: None,
        input: None,
        processors: None,
        capture: None,
    };
    edit.apply(&mut context).unwrap();
    h.events.set_global_parameter("level", 0.5).unwrap();
    h.tick();
    let rows = h.events.audio_bus_binding_inspection();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].parameter, "level");
    assert_eq!(rows[0].target, volume_of("Nowhere"));
    assert_eq!(rows[0].value, Some(0.5));
    assert!(rows[0].error.as_deref().unwrap().contains("Nowhere"));
    let inspection = AudioInspection::capture(&h.audio, &h.mixer, Some(&h.events), None)
        .sync
        .unwrap();
    assert_eq!(inspection.bus_bindings, rows);
}

#[test]
fn the_plugin_writes_bound_volumes_each_frame() {
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings::default());
    app.add_plugin(AudioPlugin::without_output());
    let events = AudioEvents::new(AudioState::of(&app.world.resource::<Audio>()), 8, 7).unwrap();
    app.add_resource(events);
    let mut events = app.world.resource_mut::<AudioEvents>();
    events
        .set_audio_bus_bindings(table(vec![unit_curve(volume_of("SFX"))]))
        .unwrap();
    events.set_global_parameter("level", 0.5).unwrap();
    app.update();
    let volume = |app: &acacia_app::App| {
        let mixer = app.world.resource::<AudioMixer>();
        mixer.bus_volume(mixer.find_bus("SFX").unwrap())
    };
    assert_eq!(volume(&app), Some(0.5));
    let mut events = app.world.resource_mut::<AudioEvents>();
    events.set_global_parameter("level", 0.25).unwrap();
    app.update();
    assert_eq!(volume(&app), Some(0.25));
}
