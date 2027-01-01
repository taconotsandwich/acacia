use acacia_app::{AuthoringSettingsProvider, SettingsProvider};
use acacia_audio::{
    AmbisonicOrder, Audio, AudioBackend, AudioEnvelopeMode, AudioEnvelopeOptions, AudioMixer, AudioMixerSettings,
    AudioObjectConfig, AudioSpatializer, engine::AudioState,
};
use acacia_audio_mixer::{config::HapticBusRow, config::SecondaryOutputRow};

use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::FieldEdit;

use super::engine::{check_rows, open_rows, stage};
use super::plans::{
    plan_clear_objects, plan_haptic, plan_objects, plan_order, plan_remove_haptic, plan_remove_secondary,
    plan_secondary,
};
use super::rows_text;

const MIXER: &str = "type = \"acacia.audio.audiomixersettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses]]\nname = \"Stems\"\nid = 2\nparent = \"Music\"\n";
const ROW_KEYS: [&str; 4] = ["secondary_outputs", "ambisonic_order", "audio_objects", "haptic_buses"];

fn secondary(name: &str, bus: &str) -> SecondaryOutputRow {
    SecondaryOutputRow {
        name: name.to_owned(),
        bus: bus.to_owned(),
        device: "alsa:monitor".to_owned(),
        backend: "alsa".to_owned(),
        volume_db: -3.0,
    }
}

fn objects(bus: &str) -> AudioObjectConfig {
    AudioObjectConfig {
        bus: bus.to_owned(),
        max_objects: 8,
        fallback: AudioSpatializer::Panning,
    }
}

fn haptic(bus: &str, device: u32) -> HapticBusRow {
    HapticBusRow {
        bus: bus.to_owned(),
        device,
        low_gain: 0.5,
        high_gain: 1.5,
        envelope: AudioEnvelopeOptions {
            attack_ms: 5.0,
            release_ms: 50.0,
            hop_size: 128,
            mode: AudioEnvelopeMode::Rms,
        },
    }
}

fn mixer() -> AudioMixerSettings {
    load_mixer(MIXER).unwrap()
}

fn with_rows() -> AudioMixerSettings {
    AudioMixerSettings {
        secondary_outputs: vec![
            secondary("Monitor", "Music"),
            SecondaryOutputRow {
                device: String::new(),
                backend: String::new(),
                ..secondary("Stream", "Stems")
            },
        ],
        ambisonic_order: AmbisonicOrder(3),
        audio_objects: vec![objects("Stems")],
        haptic_buses: vec![haptic("Music", 1), haptic("Stems", 2)],
        ..mixer()
    }
}

fn set(edit: &FieldEdit) -> (&str, &str) {
    match edit {
        FieldEdit::Set { path, value } => (path, value),
        other => panic!("{other:?} is not a set"),
    }
}

#[test]
fn every_row_round_trips_through_the_settings_table() {
    let config = with_rows();
    let table = config.to_value_table().unwrap();
    for key in ROW_KEYS {
        assert!(table.contains_key(key), "{key} is not in the table");
    }
    assert_eq!(AudioMixerSettings::from_settings_table(&table).unwrap(), config);
}

#[test]
fn a_file_without_rows_reads_as_the_defaults_and_writes_none() {
    let table = AudioMixerSettings::default().to_value_table().unwrap();
    for key in ROW_KEYS {
        assert!(!table.contains_key(key), "{key} is in the default table");
    }
    let empty = AudioMixerSettings::from_settings_table(&Default::default()).unwrap();
    assert_eq!(empty, AudioMixerSettings::default());
    assert_eq!(empty.ambisonic_order, AmbisonicOrder::default());
    assert_eq!(
        check_rows(&mixer()),
        Ok(()),
        "a file with no rows passes without an engine"
    );
    assert_eq!(rows_text(&mixer()), "Ambisonic order 1");
}

#[test]
fn an_unfinished_row_loads_and_the_engine_refuses_it() {
    let root = "type = \"acacia.audio.audiomixersettings\"\n\
        secondary_outputs = [{ name = \"\", bus = \"\", device = \"\", backend = \"\", volume_db = 0.0 }]\n\
        audio_objects = [{ bus = \"\", max_objects = 0, fallback = \"Panning\" }]\n\
        haptic_buses = [{ bus = \"\", device = 0, low_gain = 0.0, high_gain = 0.0, envelope = { attack_ms = 0.0, release_ms = 0.0, hop_size = 0, mode = \"Peak\" } }]\n";
    let config = load_mixer(root).unwrap();
    assert_eq!(config.secondary_outputs.len(), 1);
    assert_eq!(config.audio_objects.len(), 1);
    assert_eq!(config.haptic_buses.len(), 1);
    let refusal = check_rows(&config).unwrap_err();
    assert!(refusal.contains("Secondary output ''"), "{refusal}");
}

#[test]
fn the_engine_reads_back_what_the_rows_say() {
    let config = with_rows();
    let app = stage(&config);
    open_rows(&app, &config).unwrap();

    let resources = app.world.resources();
    let audio = resources.borrow::<Audio>().unwrap();
    let state = AudioState::of(&audio);
    assert!(resources.borrow_mut::<AudioMixer>().is_some());
    assert_eq!(
        state.secondary_output_names().collect::<Vec<_>>(),
        ["Monitor", "Stream"]
    );
    for row in &config.secondary_outputs {
        assert_eq!(
            state.secondary_output_config(&row.name),
            Some(&row.output_config().unwrap())
        );
    }
    let monitor = state.secondary_output_config("Monitor").unwrap();
    assert_eq!(monitor.device.as_deref(), Some("alsa:monitor"));
    assert_eq!(monitor.backend, Some(AudioBackend::Alsa));
    let stream = state.secondary_output_config("Stream").unwrap();
    assert_eq!((stream.device.as_deref(), stream.backend), (None, None));

    assert_eq!(state.audio_object_config(), Some(&objects("Stems")));

    assert_eq!(state.haptic_buses().collect::<Vec<_>>(), ["Music", "Stems"]);
    for row in &config.haptic_buses {
        let (device, _, low, high) = state.haptic_bus(&row.bus).unwrap();
        assert_eq!((device, low, high), (row.device, row.low_gain, row.high_gain));
        assert_eq!(state.haptic_bus_envelope(&row.bus), Some(row.envelope));
    }
    drop(audio);
    assert_eq!(check_rows(&config), Ok(()));
}

#[test]
fn the_engine_refuses_rows_it_cannot_open() {
    for (config, why) in [
        (
            AudioMixerSettings {
                secondary_outputs: vec![secondary("Monitor", "Nowhere")],
                ..mixer()
            },
            "Secondary output 'Monitor'",
        ),
        (
            AudioMixerSettings {
                secondary_outputs: vec![secondary("Monitor", "Music"), secondary("Monitor", "Stems")],
                ..mixer()
            },
            "already open",
        ),
        (
            AudioMixerSettings {
                secondary_outputs: vec![SecondaryOutputRow {
                    backend: "nothing".to_owned(),
                    ..secondary("Monitor", "Music")
                }],
                ..mixer()
            },
            "'nothing' is not an audio backend",
        ),
        (
            AudioMixerSettings {
                secondary_outputs: vec![SecondaryOutputRow {
                    backend: "wasapi".to_owned(),
                    ..secondary("Monitor", "Music")
                }],
                ..mixer()
            },
            "device identity must belong",
        ),
        (
            AudioMixerSettings {
                audio_objects: vec![objects("Nowhere")],
                ..mixer()
            },
            "Audio objects on 'Nowhere'",
        ),
        (
            AudioMixerSettings {
                audio_objects: vec![objects("Music"), objects("Stems")],
                ..mixer()
            },
            "takes one audio objects row",
        ),
        (
            AudioMixerSettings {
                haptic_buses: vec![haptic("Nowhere", 1)],
                ..mixer()
            },
            "Haptic bus 'Nowhere'",
        ),
        (
            AudioMixerSettings {
                haptic_buses: vec![haptic("Music", 1), haptic("Stems", 1)],
                ..mixer()
            },
            "device",
        ),
        (
            AudioMixerSettings {
                ambisonic_order: AmbisonicOrder(6),
                ..mixer()
            },
            "between 1 and 5",
        ),
    ] {
        let refusal = check_rows(&config).unwrap_err();
        assert!(refusal.contains(why), "{refusal} does not name {why}");
    }
}

#[test]
fn a_new_row_adds_a_place_and_an_existing_one_only_sets_its_fields() {
    let config = with_rows();

    let new = plan_secondary(&config, secondary("Headset", "Music")).unwrap();
    assert!(matches!(&new.edits[0], FieldEdit::Add { path } if path == "secondary_outputs"));
    assert_eq!(
        new.edits[1..].iter().map(set).collect::<Vec<_>>(),
        [
            ("secondary_outputs[2].name", "Headset"),
            ("secondary_outputs[2].bus", "Music"),
            ("secondary_outputs[2].device", "alsa:monitor"),
            ("secondary_outputs[2].backend", "alsa"),
            ("secondary_outputs[2].volume_db", "-3"),
        ]
    );

    let existing = plan_secondary(&config, secondary("Stream", "Music")).unwrap();
    assert_eq!(existing.edits.len(), 5);
    assert_eq!(set(&existing.edits[0]), ("secondary_outputs[1].name", "Stream"));

    let new = plan_haptic(&mixer(), haptic("Music", 1)).unwrap();
    assert!(matches!(&new.edits[0], FieldEdit::Add { path } if path == "haptic_buses"));
    assert_eq!(
        new.edits[1..].iter().map(set).collect::<Vec<_>>(),
        [
            ("haptic_buses[0].bus", "Music"),
            ("haptic_buses[0].device", "1"),
            ("haptic_buses[0].low_gain", "0.5"),
            ("haptic_buses[0].high_gain", "1.5"),
            ("haptic_buses[0].envelope.attack_ms", "5"),
            ("haptic_buses[0].envelope.release_ms", "50"),
            ("haptic_buses[0].envelope.hop_size", "128"),
            ("haptic_buses[0].envelope.mode", "Rms"),
        ]
    );
    let existing = plan_haptic(&config, haptic("Stems", 2)).unwrap();
    assert_eq!(existing.edits.len(), 8);
    assert_eq!(set(&existing.edits[0]), ("haptic_buses[1].bus", "Stems"));

    let new = plan_objects(&mixer(), objects("Music")).unwrap();
    assert!(matches!(&new.edits[0], FieldEdit::Add { path } if path == "audio_objects"));
    assert_eq!(
        new.edits[1..].iter().map(set).collect::<Vec<_>>(),
        [
            ("audio_objects[0].bus", "Music"),
            ("audio_objects[0].max_objects", "8"),
            ("audio_objects[0].fallback", "Panning"),
        ]
    );
    let existing = plan_objects(&config, objects("Music")).unwrap();
    assert_eq!(existing.edits.len(), 3, "the engine's one row is replaced");

    let order = plan_order(AmbisonicOrder(3)).unwrap();
    assert_eq!(set(&order.edits[0]), ("ambisonic_order", "3"));
}

#[test]
fn a_refused_row_plans_no_edit() {
    let config = with_rows();
    for refusal in [
        plan_secondary(&config, secondary("", "Music")),
        plan_secondary(&config, secondary("Headset", "Nowhere")),
        plan_objects(&config, objects("Nowhere")),
        plan_objects(
            &config,
            AudioObjectConfig {
                max_objects: 0,
                ..objects("Music")
            },
        ),
        plan_haptic(&config, haptic("Nowhere", 3)),
        plan_haptic(
            &mixer(),
            HapticBusRow {
                low_gain: -1.0,
                ..haptic("Music", 1)
            },
        ),
        plan_order(AmbisonicOrder(6)),
        plan_order(AmbisonicOrder(0)),
        plan_remove_secondary(&config, "Nobody"),
        plan_remove_haptic(&config, "Nobody"),
        plan_clear_objects(&mixer()),
    ] {
        assert!(refusal.is_err(), "{refusal:?} was not refused");
    }
}

#[test]
fn a_row_the_engine_now_refuses_can_still_be_taken_out() {
    let mut config = with_rows();
    config.buses.retain(|bus| bus.name == "Music");
    assert!(check_rows(&config).is_err());

    let remove = plan_remove_secondary(&config, "Stream").unwrap();
    assert!(matches!(
        &remove.edits[..],
        [FieldEdit::Remove { path, index: 1 }] if path == "secondary_outputs"
    ));
    let remove = plan_remove_haptic(&config, "Stems").unwrap();
    assert!(matches!(
        &remove.edits[..],
        [FieldEdit::Remove { path, index: 1 }] if path == "haptic_buses"
    ));
    let clear = plan_clear_objects(&config).unwrap();
    assert!(matches!(
        &clear.edits[..],
        [FieldEdit::Remove { path, index: 0 }] if path == "audio_objects"
    ));
}

#[test]
fn a_file_of_two_objects_rows_clears_from_the_last() {
    let config = AudioMixerSettings {
        audio_objects: vec![objects("Music"), objects("Stems")],
        ..mixer()
    };
    let clear = plan_clear_objects(&config).unwrap();
    assert!(matches!(
        &clear.edits[..],
        [FieldEdit::Remove { index: 1, .. }, FieldEdit::Remove { index: 0, .. }]
    ));
}

#[test]
fn the_rows_are_shown_one_to_a_line() {
    let shown = rows_text(&with_rows());
    assert_eq!(
        shown.lines().collect::<Vec<_>>(),
        [
            "Ambisonic order 3",
            "Secondary output Monitor on Music: device alsa:monitor, backend alsa, -3 dB",
            "Secondary output Stream on Stems: device default, backend default, -3 dB",
            "Audio objects on Stems: up to 8, then Panning",
            "Haptic bus Music: device 1, low 0.5, high 1.5, attack 5 ms, release 50 ms, hop 128, Rms",
            "Haptic bus Stems: device 2, low 0.5, high 1.5, attack 5 ms, release 50 ms, hop 128, Rms",
        ]
    );
}

/// The clear button takes the objects row out of the project's mixer
/// settings, as one undo step.
#[test]
fn clearing_the_objects_edits_them_out_of_the_mixer_settings() {
    use acacia_audio_session_editor::catalog::{MIXER_CATEGORY, MIXER_DATA_TYPE};
    use acacia_audio_session_editor::document::{DocumentSession, MIXER_SETTINGS_PATH};
    use acacia_editor_protocol::routes::api;
    use acacia_editor_rs::json;

    use crate::editor::{Editor, with_host};

    let objects = "audio_objects = [{ bus = \"Stems\", max_objects = 8, fallback = \"Panning\" }]\n";
    let (header, tables) = MIXER.split_once('\n').unwrap();
    let editor = Editor::new(|route, _| match route {
        api::EDITOR_SESSION_SETTINGS_PAGE_GET_REVISION => Ok(json!("r1")),
        api::EDITOR_SESSION_SETTINGS_PAGE_EDIT_FIELDS => Ok(json!(null)),
        _ => Err(format!("No route '{route}' in this editor")),
    })
    .with_file(MIXER_SETTINGS_PATH, &format!("{header}\n{objects}{tables}"))
    .with_panel_window();
    editor.inside(|| {
        let mut document =
            DocumentSession::open_settings(MIXER_CATEGORY, MIXER_SETTINGS_PATH, MIXER_DATA_TYPE).unwrap();
        with_host(&mut document, |host| {
            super::OutputPanel::default().command(host, super::OBJECTS_CLEAR)
        })
        .unwrap();
    });
    let edits: Vec<_> = editor
        .asked(api::EDITOR_SESSION_SETTINGS_PAGE_EDIT_FIELDS)
        .into_iter()
        .map(|arguments| (arguments["undoLabel"].clone(), arguments["edits"].clone()))
        .collect();
    assert_eq!(
        edits,
        [(
            json!("Clear audio objects"),
            json!([{ "path": "audio_objects", "op": "remove", "index": 0 }])
        )]
    );
}
