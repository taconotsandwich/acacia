//! The voice graph against a real game over a real socket, set beside the values
//! the mix's own tests prove in `crates/acacia-audio/src/tests/mixer`.

use acacia_audio::engine::RawId as _;
use std::f32::consts::FRAC_1_SQRT_2;

use acacia_audio::{
    AudioBusId, AudioGeometryDimension, AudioHdrConfig, AudioHdrReleaseMode, AudioReflectSettings, AudioVoiceId,
    BusHdrInspection, ListenerReverbBusTarget, ListenerReverbZoneContribution, ListenerSpatialInspection,
    MixInspection, ReflectInspection, ReverbBusSlotInspection, RoomPortalInspection, RoomPortalRouteInspection,
    SpatialInspection, VoiceContributionInspection, VoicePathInspection,
};
use acacia_zone_editor::debugger::report::{ZoneDebugDimension, ZoneDebugQueryRequest};
use serde_json::json;

use super::*;
use crate::live::views::testing::{Game, Scripted, inspection, observation};
use acacia_audio_session_editor::live::LiveStatus;

const MASTER: AudioBusId = AudioBusId::MASTER;
/// Full-scale controls sit 12 dB over this window, so it holds 9 dB.
fn window() -> AudioHdrConfig {
    AudioHdrConfig::default()
        .with_threshold_db(-12.0)
        .with_ratio(4.0)
        .with_attack_seconds(0.0)
        .with_release_seconds(0.0)
        .with_release_mode(AudioHdrReleaseMode::Exponential)
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} against {expected}");
}

#[test]
fn a_voice_under_a_window_reads_what_the_mix_proves() {
    let mut game = Game::start();
    let mut client = game.client();
    game.state.set_bus_hdr(MASTER, Some(window())).unwrap();
    let voice = game.hold(0.5);
    let mut view = VoiceGraphView::default();
    let expected_voice = format!("Voice {}: gain -12.0 dB, peak -18.0 dB, RMS -18.0 dB", voice.raw());
    game.drive(&mut client, "the window to hold and the peak to fall", |client| {
        view.update(&*client);
        view.text().voices.contains(&expected_voice)
    });

    // As `an_hdr_window_lands_in_the_gain_and_the_meter` has them.
    let seen = client.observation().unwrap();
    let mix = seen.snapshot.mix.as_ref().unwrap();
    let window_gain = 10.0_f32.powf(-9.0 / 20.0);
    let reading = &mix.voices[0];
    close(reading.rendered_gain, FRAC_1_SQRT_2 * window_gain);
    close(reading.rms, 0.5 * FRAC_1_SQRT_2 * window_gain);
    close(reading.peak, 0.5 * FRAC_1_SQRT_2 * window_gain);
    close(mix.hdr[0].reduction_db, 9.0);

    let text = view.text();
    assert_eq!(text.status, "Live.");
    assert_eq!(text.windows, "Master: window at -12.0 dB, 4.0:1, lowering 9.0 dB");
    assert_eq!(
        text.voices,
        format!("{expected_voice}\n  Through Master: window at -12.0 dB, 4.0:1, lowering 9.0 dB")
    );

    // The box narrows it to the voice, and says when there is no such voice.
    view.voice_field = voice.raw().to_string();
    assert_eq!(view.text().voices, text.voices);
    view.voice_field = "4096".to_owned();
    assert_eq!(view.text().voices, "Voice 4096 is not sounding.");
    view.voice_field = "x".to_owned();
    assert_eq!(view.text().voices, "'x' is not a voice's number.");
    view.voice_field.clear();

    // A window taken away reads gone once it has let go.
    game.state.set_bus_hdr(MASTER, None).unwrap();
    game.drive(&mut client, "the window to go", |client| {
        view.update(&*client);
        view.text().windows == "No bus has a window."
    });
}

fn path() -> serde_json::Value {
    json!({
        "gain": 0.5,
        "offset": [3.0, 4.0, 0.0],
        "occlusion": {"occlusion": 0.25, "obstruction": 0.75},
    })
}

fn a_voice(voice: u32, paths: Vec<VoicePathInspection>) -> VoiceContributionInspection {
    VoiceContributionInspection {
        voice: AudioVoiceId::from_raw(voice),
        rendered_gain: 1.0,
        bus: MASTER,
        bus_path: vec!["Master".to_owned()],
        peak: 0.5,
        rms: 0.25,
        paths,
    }
}

fn watching(mix: MixInspection, reflect: Option<ReflectInspection>) -> VoiceGraphView {
    let mut snapshot = inspection();
    snapshot.mix = Some(mix);
    snapshot.reflect = reflect;
    let link = Scripted {
        status: Some(LiveStatus::Connected { runtime: 1 }),
        observation: Some(observation(1, 1, snapshot)),
        ..Default::default()
    };
    let mut view = VoiceGraphView::default();
    view.update(&link);
    view
}

#[test]
fn a_room_route_and_its_reflections_read_as_reported() {
    let snapshot = inspection();
    let mix = MixInspection {
        voices: vec![a_voice(
            7,
            vec![VoicePathInspection {
                listener: 1,
                path: serde_json::from_value(path()).unwrap(),
            }],
        )],
        analysis: Vec::new(),
        hdr: vec![BusHdrInspection {
            bus: MASTER,
            threshold_db: -12.0,
            ratio: 4.0,
            reduction_db: 3.5,
        }],
    };
    let reflect: ReflectInspection = serde_json::from_value(json!({
        "settings": AudioReflectSettings::default(),
        "voices": [{
            "voice": 7,
            "taps": [{
                "id": 9,
                "listener": 0,
                "path": path(),
                "delay_frames": snapshot.sample_rate / 100,
            }],
        }],
    }))
    .unwrap();
    assert_eq!(
        watching(mix, Some(reflect)).text().voices,
        [
            "Voice 7: gain 0.0 dB, peak -6.0 dB, RMS -12.0 dB",
            "  Room route to listener 2: open 0.50, heard 5.00 away from the source, occlusion 0.25, obstruction 0.75",
            "  Reflection 9 to listener 1: 10.0 ms later, open 0.50, heard 5.00 away from the source, occlusion 0.25, obstruction 0.75",
            "  Through Master: window at -12.0 dB, 4.0:1, lowering 3.5 dB",
        ]
        .join("\n")
    );
}

#[test]
fn however_many_voices_the_text_stays_bounded_and_says_so() {
    let mix = MixInspection {
        voices: (0..256).map(|voice| a_voice(voice, Vec::new())).collect(),
        analysis: Vec::new(),
        hdr: Vec::new(),
    };
    let voices = watching(mix, None).text().voices;
    assert_eq!(voices.lines().count(), MAX_ROWS + 1);
    assert!(voices.ends_with("\n224 more voices not shown."), "{voices}");
}

#[test]
fn no_game_reads_as_nothing_and_a_quiet_one_says_so() {
    let mut link = Scripted::default();
    let mut view = VoiceGraphView::default();
    view.update(&link);
    assert_eq!(
        view.text(),
        VoiceGraphText {
            status: "Not playing.".to_owned(),
            ..Default::default()
        }
    );

    link.status = Some(LiveStatus::Connected { runtime: 1 });
    link.observation = Some(observation(1, 1, inspection()));
    view.update(&link);
    assert_eq!(view.text().voices, "No voice is putting sound into the mix.");
    assert_eq!(view.text().windows, "No bus has a window.");

    // The last game's values do not pass for the next one's.
    link.status = None;
    view.update(&link);
    assert_eq!(view.text().voices, "");
}

#[test]
fn voice_graph_and_profiler_render_listener_sends_bus_slots_fades_rooms_portals_and_debugger_query() {
    let mut snapshot = inspection();
    snapshot.spatial = Some(SpatialInspection {
        listeners: vec![ListenerSpatialInspection {
            index: 0,
            enabled: true,
            position: [3.0, 4.0, 5.0],
            dimension: AudioGeometryDimension::ThreeD,
            zone_layers: 0b101,
            winning_room: Some("Cathedral".to_owned()),
            room_priority: Some(12),
            contributions: vec![ListenerReverbZoneContribution {
                dimension: AudioGeometryDimension::ThreeD,
                bus: AudioBusId::from_raw(9),
                bus_name: "ReverbHall".to_owned(),
                bus_slot: 0,
                priority: 12,
                raw_weight: 0.8,
                normalized_weight: 0.8,
                level: 0.5,
                contribution: 0.4,
                blend_distance: 2.0,
                fade_seconds: 0.25,
                layers: 0b101,
                from_room: true,
            }],
            bus_targets: vec![ListenerReverbBusTarget {
                slot: 0,
                bus: AudioBusId::from_raw(9),
                bus_name: "ReverbHall".to_owned(),
                target_level: 0.4,
            }],
        }],
        reverb_slots: vec![
            ReverbBusSlotInspection {
                slot: 0,
                bus: Some(AudioBusId::from_raw(9)),
                bus_name: Some("ReverbHall".to_owned()),
                active: true,
                retiring: false,
                target_level: 0.4,
                current_level: 0.2,
                fade_active: true,
                fade_seconds: 0.25,
                fade_elapsed_samples: 1200,
                fade_duration_samples: 12000,
                drain_frames: 0,
                active_voices: 2,
                retiring_voices: 0,
            },
            ReverbBusSlotInspection {
                slot: 1,
                bus: Some(AudioBusId::from_raw(10)),
                bus_name: Some("Chamber".to_owned()),
                active: false,
                retiring: true,
                target_level: 0.0,
                current_level: 0.0,
                fade_active: false,
                fade_seconds: 0.1,
                fade_elapsed_samples: 0,
                fade_duration_samples: 0,
                drain_frames: 64,
                active_voices: 0,
                retiring_voices: 1,
            },
        ],
        portals: vec![RoomPortalInspection {
            dimension: AudioGeometryDimension::ThreeD,
            name: "Archway".to_owned(),
            front_room: Some("Cathedral".to_owned()),
            back_room: None,
            openness: 0.8,
            active: true,
        }],
        portal_routes: vec![RoomPortalRouteInspection {
            voice: AudioVoiceId::from_raw(7),
            listener: 0,
            dimension: AudioGeometryDimension::ThreeD,
            source_room: None,
            listener_room: Some("Cathedral".to_owned()),
            portals: vec!["Archway".to_owned()],
            openness: 0.8,
            angle: 15.0_f32.to_radians(),
            transmission_gain: 0.8,
        }],
        issues: vec!["reverb sends: at most eight reverb buses can be active".to_owned()],
    });

    let mut link = Scripted {
        status: Some(LiveStatus::Connected { runtime: 1 }),
        observation: Some(observation(1, 1, snapshot.clone())),
        ..Default::default()
    };
    let mut vg = VoiceGraphView::default();
    vg.update(&link);
    let vg_text = vg.text();
    assert!(
        vg_text
            .listeners
            .contains("Listener 0: 3D at [3.00, 4.00, 5.00], layers 0x5, room 'Cathedral' (priority 12)")
    );
    assert!(
        vg_text
            .listeners
            .contains("Room send -> ReverbHall (slot 0): target 0.40")
    );
    assert!(
        vg_text
            .reverb_sends
            .contains("Slot 0 -> ReverbHall: active, fading (1200/12000 samples, 0.25s)")
    );
    assert!(
        vg_text
            .reverb_sends
            .contains("Slot 1 -> Chamber: retiring (voices 1, drain 64 frames)")
    );
    assert!(
        vg_text
            .reverb_sends
            .contains("Portal 'Archway' [3D]: Cathedral <-> outdoors, open 0.80 (active)")
    );
    assert!(
        vg_text
            .reverb_sends
            .contains("Portal route Voice 7 -> Listener 0 [3D]: outdoors -> Cathedral via [Archway]")
    );
    assert!(
        vg_text
            .reverb_sends
            .contains("Issue: reverb sends: at most eight reverb buses can be active")
    );

    assert_eq!(
        vg.selected_listener_query().unwrap(),
        ZoneDebugQueryRequest {
            dimension: Some(ZoneDebugDimension::ThreeD),
            point: Some([3.0, 4.0, 5.0]),
            layers: Some(0b101),
            ..Default::default()
        }
    );
    vg.listener_field = "9".to_owned();
    assert!(vg.selected_listener_query().is_err());

    let mut prof = crate::live::views::profiler::ProfilerView::default();
    prof.update(&link);
    let prof_text = prof.text(std::time::Instant::now());
    assert!(prof_text.spatial.contains("Cathedral"));
    assert!(prof_text.spatial.contains("ReverbHall"));
    assert!(prof_text.spatial.contains("Archway"));

    link.status = None;
    vg.update(&link);
    assert!(vg.selected_listener_query().is_err());
}
