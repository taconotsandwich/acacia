//! Interactive music the way a Wwise score is built: a Music Switch Container
//! over segments that keep their own tempo, a transition matrix, and a stinger
//! a game Trigger plays.

use super::*;
use crate::event::AudioMusicTriggerStatus;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::schema::SwitchCase;
use acacia_audio_event_model::{
    music_switch::MusicRuleMatch, music_switch::MusicSwitchContainer, music_switch::MusicTransitionRule,
    stinger::MusicSync, stinger::Stinger, stinger::StingerTable, tempo::TimelineTempo,
};
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;

/// A bar of the 90 bpm exploration segment.
const EXPLORE_BAR: u64 = 4 * 32_000;
/// A beat of the 120 bpm combat segment.
const COMBAT_BEAT: u64 = 24_000;

/// A segment `path` holding one level, on a grid of its own.
fn segment(h: &mut Harness, path: &str, amplitude: f32, bpm: f64) {
    tone(h, path, amplitude);
    let mut data = named(path, Instrument::Single { clip: path.into() });
    data.timeline.tempo = Some(TimelineTempo {
        bpm,
        ..Default::default()
    });
    asset(h, path, data);
}

/// Music on a global `threat` Switch, the way a Wwise score follows a State:
/// every move waits for the next bar of the segment playing, and the Trigger
/// `hit` plays a stinger on the next beat.
fn score(h: &mut Harness) -> Arc<AudioEventDefinition> {
    segment(h, "explore", 0.5, 90.0);
    segment(h, "combat", 0.25, 120.0);
    leaf(h, "hit", 0.125);
    let music = MusicSwitchContainer {
        parameter: "threat".into(),
        cases: ["explore", "combat"]
            .map(|label| SwitchCase {
                label: label.into(),
                event: label.into(),
            })
            .into(),
        default_event: None,
        rules: vec![MusicTransitionRule {
            from: MusicRuleMatch::Any,
            to: MusicRuleMatch::Any,
            sync: MusicSync::NextBar,
            fade_out: AudioFade::IMMEDIATE,
            fade_in: AudioFade::IMMEDIATE,
            bridge: None,
            destination_marker: None,
        }],
        stingers: StingerTable {
            entries: vec![Stinger {
                trigger: "hit".into(),
                event: "hit".into(),
                sync: MusicSync::NextBeat,
                dont_repeat_seconds: 0.0,
            }],
        },
        child: Default::default(),
    };
    let mut data = named("music", Instrument::MusicSwitch(music));
    data.parameters = vec![AudioEventParameterInfo {
        name: "threat".into(),
        kind: ParameterKind::Labeled {
            labels: vec!["explore".into(), "combat".into()],
            default: 0,
        },
        flags: AudioEventParameterFlags::GLOBAL,
    }];
    asset(h, "music", data)
}

/// The first frame from `from` on whose sample is not `level`.
fn change(output: &[f32], from: u64, level: f32) -> u64 {
    output
        .iter()
        .step_by(2)
        .enumerate()
        .skip(from as usize)
        .find(|(_, sample)| (**sample - level).abs() > 1e-5)
        .map(|(frame, _)| frame as u64)
        .expect("a change")
}

#[test]
fn a_global_switch_moves_the_music_on_the_bar_of_its_tempo_and_a_trigger_lands_on_the_beat() {
    for block in [64, 480, 1024] {
        let what = format!("block {block}");
        let mut h = Harness::new(256);
        let score = score(&mut h);
        let music = begin(&mut h, score);
        frame(&mut h);
        let mut output = play(&mut h, 9_600, block);

        // Combat begins a tenth of a second in. Exploration plays to the end of
        // its first bar at 90 bpm, and combat comes in on that sample.
        h.events.set_global_parameter("threat", 1.0).unwrap();
        frame(&mut h);
        output.extend(play(&mut h, EXPLORE_BAR as usize + 2_000 - 9_600, block));
        assert_eq!(change(&output, 0, gain(0.5)), EXPLORE_BAR, "{what}");
        level(&output[EXPLORE_BAR as usize * 2..], gain(0.25));

        // A Trigger posted just after takes the next beat of combat's own
        // grid, which counts from where combat came in.
        h.events.post_trigger(music, "hit").unwrap();
        frame(&mut h);
        let posted = output.len() as u64 / 2;
        output.extend(play(&mut h, 2 * COMBAT_BEAT as usize, block));
        let landed = EXPLORE_BAR + COMBAT_BEAT;
        assert_eq!(change(&output, posted, gain(0.25)), landed, "{what}");
        level(&output[landed as usize * 2..], gain(0.25) + gain(0.125));
        assert_eq!(
            h.events.trigger_status(music, "hit").unwrap(),
            AudioMusicTriggerStatus {
                pending: false,
                last_start_sample: Some(landed),
                error: None,
            },
            "{what}"
        );
    }
}
