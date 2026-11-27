//! The voice graph against a real game over a real socket, set beside the values
//! the mix's own tests prove in `crates/acacia-audio/src/tests/mixer`.

use std::f32::consts::FRAC_1_SQRT_2;

use acacia_audio::{
    AudioReflectSettings, BusHdrInspection, BusId, HdrConfig, HdrReleaseMode, MixInspection,
    ReflectInspection, VoiceContributionInspection, VoiceId, VoicePathInspection,
};
use serde_json::json;

use super::*;
use crate::live::views::testing::{Game, Scripted, inspection, observation};
use acacia_audio_session_editor::live::LiveStatus;

const MASTER: BusId = BusId(0);
/// Full-scale controls sit 12 dB over this window, so it holds 9 dB.
const WINDOW: HdrConfig = HdrConfig {
    threshold_db: -12.0,
    ratio: 4.0,
    attack_seconds: 0.0,
    release_seconds: 0.0,
    release_mode: HdrReleaseMode::Exponential,
};

fn close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-5,
        "{actual} against {expected}"
    );
}

#[test]
fn a_voice_under_a_window_reads_what_the_mix_proves() {
    let mut game = Game::start();
    let mut client = game.client();
    game.state.set_bus_hdr(MASTER, Some(WINDOW)).unwrap();
    let voice = game.hold(0.5);
    let mut view = VoiceGraphView::default();
    let expected_voice = format!(
        "Voice {}: gain -12.0 dB, peak -18.0 dB, RMS -18.0 dB",
        voice.0
    );
    game.drive(
        &mut client,
        "the window to hold and the peak to fall",
        |client| {
            view.update(&*client);
            view.text().voices.contains(&expected_voice)
        },
    );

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
    assert_eq!(
        text.windows,
        "Master: window at -12.0 dB, 4.0:1, lowering 9.0 dB"
    );
    assert_eq!(
        text.voices,
        format!("{expected_voice}\n  Through Master: window at -12.0 dB, 4.0:1, lowering 9.0 dB")
    );

    // The box narrows it to the voice, and says when there is no such voice.
    view.voice_field = voice.0.to_string();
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
        voice: VoiceId(voice),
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
    assert_eq!(
        view.text().voices,
        "No voice is putting sound into the mix."
    );
    assert_eq!(view.text().windows, "No bus has a window.");

    // The last game's values do not pass for the next one's.
    link.status = None;
    view.update(&link);
    assert_eq!(view.text().voices, "");
}
