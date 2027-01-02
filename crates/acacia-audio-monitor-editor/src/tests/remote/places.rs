//! Where each edit goes, what each place holds, and how a change stands: what
//! the file and a report of the game decide, with no socket between them.

use acacia_audio::engine::AudioEffectInternal as _;
use std::sync::Arc;

use acacia_audio::{
    AudioBusId, AudioEffect, AudioEffectKind, AudioEffectParameterValue, AudioEffectTargetKind, AudioEventDefinition,
    AudioEventInspection, AudioFade, AudioHdrConfig, AudioInspection, AudioLiveEdit, AudioSendTap, AudioVoiceId,
    ParameterKind,
};
use acacia_audio_mixer::config::db_to_linear;

use super::super::authored::{plan_mixer, set_event_default};
use super::super::changes::keep;
use super::*;
use crate::live::views::mix_edit;
use acacia_audio_mixer_editor::mixer::{parse_release_mode, plan_set_window};
use acacia_audio_session_editor::document::FieldEdit;

pub(super) const EVENT: &str = r#"type = "acacia.audio.audioevent"
name = "footstep"
bus = "Master"
priority = 128
max_instances = 4
stealing = "none"

[instrument]
type = "single"
clip = "project://assets/step.wav"

[[parameters]]
name = "surface"
kind = { type = "continuous", min = 0.0, max = 1.0, default = 0.25 }

[[parameters]]
name = "material"
kind = { type = "labeled", labels = ["stone", "wood"], default = 0 }
"#;

fn bus(mix: &AudioInspection, path: &str) -> AudioBusId {
    mix.buses.iter().find(|held| held.path == path).unwrap().id
}

#[test]
fn an_edit_with_a_home_is_named_by_what_outlives_the_run() {
    let mut audio = Audio::new();
    let definition: AudioEventDefinition = toml::from_str(EVENT).unwrap();
    let event = audio.events.create(Arc::new(definition)).unwrap();
    let mix = audio.snapshot();
    let music = mix.buses.iter().find(|held| held.path == "Music").unwrap();
    let effect = music.effects[0].handle;
    let index = music.effects[0]
        .parameters
        .iter()
        .position(|parameter| parameter.descriptor.name == "gain_db")
        .unwrap();
    let group = mix.vcas.iter().find(|held| held.name == "Group").unwrap().id;
    let window = AudioHdrConfig::default()
        .with_threshold_db(-20.0)
        .with_ratio(2.0)
        .with_attack_seconds(0.25)
        .with_release_seconds(1.0)
        .with_release_mode(parse_release_mode("linear").unwrap());
    let asset = |instance: &AudioEventInspection| Ok(format!("id-of-{}", instance.name));
    let window_edit =
        mix_edit(serde_json::json!({ "operation": "bus_hdr", "bus": music.id, "config": window })).unwrap();
    let output_edit: AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "output",
        "edit": { "operation": "secondary_volume", "name": "Monitor", "volume_db": -4.5 },
    }))
    .unwrap();
    let table = vec![
        (
            AudioLiveEdit::BusVolume {
                bus: music.id,
                volume: db_to_linear(-6.5),
                fade: AudioFade::IMMEDIATE,
            },
            music_volume(),
            number(-6.5),
        ),
        (
            AudioLiveEdit::BusVolume {
                bus: bus(&mix, "Master"),
                volume: db_to_linear(-1.0),
                fade: AudioFade::IMMEDIATE,
            },
            RemoteTarget::BusVolume {
                bus: "Master".to_owned(),
            },
            number(-1.0),
        ),
        (
            AudioLiveEdit::VcaVolume {
                vca: group,
                volume: db_to_linear(-2.0),
                fade: AudioFade::IMMEDIATE,
            },
            RemoteTarget::VcaVolume {
                vca: "Group".to_owned(),
            },
            number(-2.0),
        ),
        (
            AudioLiveEdit::BusSend {
                source: music.id,
                target: bus(&mix, "Return"),
                level: 0.1,
                tap: AudioSendTap::PreFader,
            },
            RemoteTarget::Send {
                source: "Music".to_owned(),
                target: "Return".to_owned(),
                tap: AudioSendTap::PreFader,
            },
            number(0.1),
        ),
        (
            AudioLiveEdit::EffectParameter {
                effect,
                index,
                value: AudioEffectParameterValue::Float(-0.1),
            },
            RemoteTarget::EffectParameter {
                bus: "Music".to_owned(),
                chain: vec![AudioEffectKind::Gain],
                position: 0,
                name: "gain_db".to_owned(),
            },
            number(-0.1),
        ),
        (
            window_edit,
            RemoteTarget::BusWindow {
                bus: "Music".to_owned(),
            },
            RemoteValue::Window(Some(window)),
        ),
        (
            output_edit,
            RemoteTarget::SecondaryVolume {
                name: "Monitor".to_owned(),
            },
            number(-4.5),
        ),
        (
            AudioLiveEdit::EventParameter {
                event,
                name: "surface".to_owned(),
                value: 0.75,
            },
            RemoteTarget::EventParameter {
                asset: "id-of-footstep".to_owned(),
                event: "footstep".to_owned(),
                parameter: "surface".to_owned(),
            },
            number(0.75),
        ),
        (
            AudioLiveEdit::EventLabel {
                event,
                name: "material".to_owned(),
                label: "wood".to_owned(),
            },
            RemoteTarget::EventParameter {
                asset: "id-of-footstep".to_owned(),
                event: "footstep".to_owned(),
                parameter: "material".to_owned(),
            },
            number(1.0),
        ),
        (
            AudioLiveEdit::GlobalParameter {
                name: "Level".to_owned(),
                value: 0.75,
            },
            RemoteTarget::GlobalParameter {
                name: "Level".to_owned(),
            },
            number(0.75),
        ),
    ];
    for (edit, target, value) in table {
        assert_eq!(map_edit(&edit, &mix, &asset), Mapped::Persistent { target, value });
    }
}

#[test]
fn a_handle_of_the_run_stays_on_the_game_and_says_why() {
    let mut audio = Audio::new();
    let definition: AudioEventDefinition = toml::from_str(EVENT).unwrap();
    let event = audio.events.create(Arc::new(definition)).unwrap();
    let mix = audio.snapshot();
    let music = bus(&mix, "Music");
    let on_voice = AudioEffect::from_parts(AudioEffectTargetKind::Voice(AudioVoiceId::from_raw(1)), 0, 1);
    let edits = [
        AudioLiveEdit::VoiceVolume {
            voice: AudioVoiceId::from_raw(1),
            volume: 0.5,
            fade: AudioFade::IMMEDIATE,
        },
        AudioLiveEdit::EffectParameter {
            effect: on_voice,
            index: 0,
            value: AudioEffectParameterValue::Float(0.5),
        },
        AudioLiveEdit::BusMute {
            bus: music,
            muted: true,
        },
        AudioLiveEdit::BusVolume {
            bus: AudioBusId::from_raw(4_000),
            volume: 0.5,
            fade: AudioFade::IMMEDIATE,
        },
        AudioLiveEdit::MasterVolume { volume: 0.5 },
    ];
    for edit in &edits {
        assert!(matches!(map_edit(edit, &mix, &no_asset), Mapped::Transient(_)));
    }
    let no_home = AudioLiveEdit::EventParameter {
        event,
        name: "surface".to_owned(),
        value: 0.5,
    };
    assert_eq!(
        map_edit(&no_home, &mix, &no_asset),
        Mapped::Transient("No such asset here.".to_owned())
    );
}

fn change(value: f64, base: Option<f64>) -> RemoteChange {
    RemoteChange {
        target: music_volume(),
        value: number(value),
        base: base.map(number),
        runtime: 1,
    }
}

fn with_volume(db: &str) -> String {
    MIXER.replace("volume_db = -3.0", &format!("volume_db = {db}"))
}

#[test]
fn how_a_change_stands_is_read_from_the_file() {
    let row = change(-6.5, Some(-3.0));
    let standing = |text: &str| row.standing(Ok(text));
    assert_eq!(standing(MIXER), Standing::Pending);
    assert_eq!(standing(&with_volume("-6.5")), Standing::Saved);
    assert_eq!(
        standing(&with_volume("-9.0")),
        Standing::Conflict {
            file: Some(number(-9.0))
        }
    );
    assert!(matches!(
        standing(&MIXER.replace("Music", "Renamed")),
        Standing::Blocked(_)
    ));
    assert!(matches!(
        row.standing(Err(RemoteMixError::ReadAsset {
            id: "x".to_owned(),
            source: Arc::new(std::io::Error::new(std::io::ErrorKind::NotFound, "gone")),
        })),
        Standing::Blocked(_)
    ));
}

#[test]
fn playing_a_place_again_moves_its_row_and_answers_a_conflict() {
    let mut rows = Vec::new();
    keep(&mut rows, music_volume(), number(-6.5), 1, Ok(MIXER));
    assert_eq!(rows, vec![change(-6.5, Some(-3.0))]);

    keep(&mut rows, music_volume(), number(-7.0), 2, Ok(MIXER));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].base, Some(number(-3.0)), "still what the file held");
    assert_eq!(rows[0].runtime, 2);

    let theirs = with_volume("-9.0");
    assert!(matches!(rows[0].standing(Ok(&theirs)), Standing::Conflict { .. }));
    keep(&mut rows, music_volume(), number(-7.5), 2, Ok(&theirs));
    assert_eq!(rows[0].base, Some(number(-9.0)));
    assert_eq!(rows[0].standing(Ok(&theirs)), Standing::Pending);

    let saved = with_volume("-7.5");
    assert_eq!(rows[0].standing(Ok(&saved)), Standing::Saved);
    keep(&mut rows, music_volume(), number(-8.0), 2, Ok(&saved));
    assert_eq!(rows[0].base, Some(number(-7.5)));
}

#[test]
fn each_place_reads_and_writes_through_the_plans() {
    let mix = format!("{MIXER}\n[[secondary_outputs]]\nname = \"Monitor\"\nbus = \"Music\"\nvolume_db = -4.0\n");
    let effect = RemoteTarget::EffectParameter {
        bus: "Music".to_owned(),
        chain: vec![AudioEffectKind::Gain],
        position: 0,
        name: "gain_db".to_owned(),
    };
    let set = FieldEdit::set;
    let table = vec![
        (
            music_volume(),
            Some(number(-3.0)),
            vec![set("buses[0].volume_db", "-6.5")],
        ),
        (
            RemoteTarget::VcaVolume {
                vca: "Group".to_owned(),
            },
            Some(number(-1.5)),
            vec![set("vcas[0].volume_db", "-6.5")],
        ),
        (
            effect.clone(),
            Some(number(-2.5)),
            vec![set("buses[0].effects[0].gain_db", "-6.5")],
        ),
        (
            RemoteTarget::SecondaryVolume {
                name: "Monitor".to_owned(),
            },
            Some(number(-4.0)),
            vec![set("secondary_outputs[0].volume_db", "-6.5")],
        ),
    ];
    for (target, held, edits) in table {
        assert_eq!(authored(&target, &mix).unwrap(), held, "{target:?}");
        assert_eq!(plan_mixer(&target, &number(-6.5), &mix).unwrap(), edits, "{target:?}");
    }

    let send = |tap| RemoteTarget::Send {
        source: "Music".to_owned(),
        target: "Return".to_owned(),
        tap,
    };
    assert_eq!(
        authored(&send(AudioSendTap::PostFader), &mix).unwrap(),
        Some(number(0.5))
    );
    assert!(
        plan_mixer(&send(AudioSendTap::PostFader), &number(0.25), &mix)
            .unwrap()
            .contains(&set("sends[0].level", "0.25"))
    );
    assert_eq!(authored(&send(AudioSendTap::PreFader), &mix).unwrap(), None);
    assert!(
        plan_mixer(&send(AudioSendTap::PreFader), &number(0.25), &mix)
            .unwrap()
            .contains(&FieldEdit::Add {
                path: "sends".to_owned()
            })
    );

    let window = AudioHdrConfig::default()
        .with_threshold_db(-20.0)
        .with_ratio(2.0)
        .with_attack_seconds(0.25)
        .with_release_seconds(1.0)
        .with_release_mode(parse_release_mode("linear").unwrap());
    let on_music = RemoteTarget::BusWindow {
        bus: "Music".to_owned(),
    };
    assert_eq!(authored(&on_music, &mix).unwrap(), Some(RemoteValue::Window(None)));
    assert_eq!(
        plan_mixer(&on_music, &RemoteValue::Window(Some(window)), &mix).unwrap(),
        plan_set_window(&mix, "Music", &window).unwrap()
    );

    let global = RemoteTarget::GlobalParameter {
        name: "Level".to_owned(),
    };
    assert_eq!(authored(&global, &mix).unwrap(), Some(number(0.5)));
    assert!(!plan_mixer(&global, &number(0.75), &mix).unwrap().is_empty());

    let reshaped = mix.replace("type = \"Gain\"", "type = \"Bitcrusher\"");
    let refused = authored(&effect, &reshaped).unwrap_err();
    assert!(
        matches!(refused, RemoteMixError::ChainMismatch { ref bus } if bus == "Music"),
        "{refused}"
    );

    let event = RemoteTarget::EventParameter {
        asset: "id".to_owned(),
        event: "footstep".to_owned(),
        parameter: "surface".to_owned(),
    };
    assert_eq!(authored(&event, EVENT).unwrap(), Some(number(0.25)));
    let mut definition: AudioEventDefinition = toml::from_str(EVENT).unwrap();
    set_event_default(&mut definition, "surface", 0.75);
    assert!(matches!(
        definition.parameters[0].kind,
        ParameterKind::Continuous { default, .. } if default == 0.75
    ));
}

#[test]
fn a_control_plays_what_its_key_names_on_the_newest_report() {
    let audio = Audio::new();
    let mix = audio.snapshot();
    let list = controls(&mix);
    let edit = |key: &str, value: &str| {
        let control = list.iter().find(|control| control.key == key);
        control.unwrap_or_else(|| panic!("no {key}")).edit(value)
    };
    let mapped = |key: &str, value: &str| map_edit(&edit(key, value).unwrap(), &mix, &no_asset);

    assert_eq!(
        mapped("bus Music", "-6.5"),
        Mapped::Persistent {
            target: music_volume(),
            value: number(-6.5)
        }
    );
    assert!(matches!(
        mapped("vca Group", "-2"),
        Mapped::Persistent {
            target: RemoteTarget::VcaVolume { .. },
            ..
        }
    ));
    assert!(matches!(
        mapped("send Music > Return PostFader", "0.25"),
        Mapped::Persistent {
            target: RemoteTarget::Send { .. },
            ..
        }
    ));
    assert!(matches!(
        mapped("effect Music 0 gain_db", "-4"),
        Mapped::Persistent {
            target: RemoteTarget::EffectParameter { .. },
            ..
        }
    ));
    assert_eq!(
        mapped("window Music", "off"),
        Mapped::Persistent {
            target: RemoteTarget::BusWindow {
                bus: "Music".to_owned()
            },
            value: RemoteValue::Window(None)
        }
    );
    let Mapped::Persistent {
        value: RemoteValue::Window(Some(window)),
        ..
    } = mapped("window Music", "-20 2 0.25 1 linear")
    else {
        panic!("a window");
    };
    assert_eq!(window.threshold_db, -20.0);
    assert!(matches!(
        edit("bus Music", "loud").unwrap_err(),
        RemoteMixError::InvalidControlValue { ref value } if value == "loud"
    ));
    assert!(matches!(
        edit("window Music", "soon").unwrap_err(),
        RemoteMixError::InvalidWindowSpec
    ));
}

#[test]
fn a_fader_reads_in_the_decibels_it_was_given() {
    for db in [-6.5, -3.0, -0.1, 0.0, 6.0, -79.5] {
        assert_eq!(gain_db(db_to_linear(db)), db);
    }
    assert_eq!(gain_db(0.0), -80.0);
}

#[test]
fn rows_are_named_from_one_and_blank_means_all() {
    assert_eq!(parse_rows("", 3).unwrap(), vec![0, 1, 2]);
    assert_eq!(parse_rows(" 3, 1 1", 3).unwrap(), vec![0, 2]);
    assert!(matches!(
        parse_rows("4", 3).unwrap_err(),
        RemoteMixError::RowOutOfRange { row: 4 }
    ));
    assert!(matches!(
        parse_rows("0", 3).unwrap_err(),
        RemoteMixError::RowOutOfRange { row: 0 }
    ));
    assert!(matches!(
        parse_rows("first", 3).unwrap_err(),
        RemoteMixError::InvalidRowNumber { ref value, .. } if value == "first"
    ));
}
