//! The mixer window over project settings. `AudioConfig` declares no fields
//! for the buses yet, so the route refuses them in a real editor; these tests
//! give the category the shape the commands need.

use super::*;
use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection};
use acacia_editor::session::EditorSession;
use acacia_editor::settings_fields::SettingsCategory;

fn field(key: &str, field_type: SettingsFieldType) -> SettingsFieldDef {
    SettingsFieldDef {
        key: key.to_string(),
        label: key.to_string(),
        field_type,
        tooltip: None,
        range: None,
        variants: None,
    }
}

fn records(key: &str, fields: Vec<SettingsFieldDef>) -> SettingsFieldDef {
    field(
        key,
        SettingsFieldType::List {
            element: Box::new(field("element", SettingsFieldType::Record { fields })),
        },
    )
}

fn mixer_category() -> SettingsCategory {
    let schema = SettingsSchema {
        sections: vec![SettingsSection {
            title: "Mixer".to_string(),
            fields: vec![
                field(
                    "master",
                    SettingsFieldType::Record {
                        fields: vec![field("volume_db", SettingsFieldType::Float)],
                    },
                ),
                records(
                    "buses",
                    vec![
                        field("name", SettingsFieldType::String),
                        field("id", SettingsFieldType::Int),
                        field("parent", SettingsFieldType::String),
                        field("volume_db", SettingsFieldType::Float),
                    ],
                ),
                records(
                    "retired_buses",
                    vec![
                        field("id", SettingsFieldType::Int),
                        field("name", SettingsFieldType::String),
                        field("replacement", SettingsFieldType::String),
                    ],
                ),
            ],
        }],
    };
    SettingsCategory::new("audio_mixer", "Audio Mixer", schema).with_type_name("AudioMixerSettings")
}

fn with_mixer_schema(session: &mut EditorSession) {
    let mut categories = acacia_editor_host::project_init::project_settings_categories();
    // The build's own category, when it has one, does not declare the buses.
    categories.retain(|category| category.key != "audio_mixer");
    categories.push(mixer_category());
    session.set_settings_categories(categories);
}

fn mixer_editor() -> Documents {
    let mut editor = Documents::package_window(MIXER_WINDOW, with_mixer_schema);
    editor.settle("the mixer presents its buses", |editor| {
        editor.shown("mixer-buses").contains("Music")
    });
    editor
}

#[test]
fn buses_are_added_and_renamed_with_undo_through_settings() {
    let _turn = managed_session_turn();
    let mut editor = mixer_editor();

    editor.type_into("mixer-bus-new-name", "Voice");
    editor.click("mixer-add-bus");
    editor.settle("the bus shows", |editor| {
        editor.shown("mixer-buses").contains("Voice")
    });
    let added = editor.disk(MIXER_PATH);
    assert!(added.contains("name = \"Voice\""), "{added}");
    assert!(added.contains("[[buses]]"), "{added}");

    editor.click(UNDO);
    editor.settle("undo removes the bus", |editor| {
        !editor.shown("mixer-buses").contains("Voice")
    });
    assert_eq!(editor.disk(MIXER_PATH), MIXER);
    editor.click(REDO);
    editor.settle("redo adds the bus", |editor| {
        editor.shown("mixer-buses").contains("Voice")
    });
    assert_eq!(editor.disk(MIXER_PATH), added);

    editor.type_into("mixer-bus-name", "Music");
    editor.type_into("mixer-bus-volume", "-6");
    editor.click("mixer-set-volume");
    editor.settle("the volume shows", |editor| {
        editor.shown("mixer-buses").contains("Music -6 dB")
    });
    assert!(editor.disk(MIXER_PATH).contains("volume_db = -6"));

    // The file is the mixer: a new editor on the project finds all of it.
    let mut editor = editor.restart(MIXER_WINDOW, with_mixer_schema);
    editor.settle("the reopened mixer shows the edits", |editor| {
        let buses = editor.shown("mixer-buses");
        buses.contains("Voice") && buses.contains("Music -6 dB")
    });
    editor.stop();
}

#[test]
fn a_rename_reaches_events_and_snapshots_as_one_undo_step() {
    let _turn = managed_session_turn();
    let mut editor = mixer_editor();
    let event = EVENT.replace("bus = \"Master\"", "bus = \"Music\"");
    editor.write_outside(EVENT_PATH, &event);

    editor.type_into("mixer-bus-name", "Music");
    editor.type_into("mixer-bus-new-name", "Score");
    editor.click("mixer-rename-bus");
    editor.settle("the bus renames", |editor| {
        editor.shown("mixer-buses").contains("Score")
    });
    let mixer = editor.disk(MIXER_PATH);
    assert!(
        mixer.contains("name = \"Score\"") && mixer.contains("parent = \"Score\""),
        "{mixer}"
    );
    assert!(editor.disk(EVENT_PATH).contains("bus = \"Score\""));
    assert!(editor.disk(SNAPSHOT_PATH).contains("Score"));

    editor.click(UNDO);
    editor.settle("undo takes the name back", |editor| {
        editor.shown("mixer-buses").contains("Music")
    });
    assert_eq!(editor.disk(MIXER_PATH), MIXER);
    assert_eq!(editor.disk(EVENT_PATH), event);
    assert_eq!(editor.disk(SNAPSHOT_PATH), SNAPSHOT);
    editor.stop();
}

#[test]
fn a_removed_bus_retires_its_id_and_a_named_bus_refuses() {
    let _turn = managed_session_turn();
    let mut editor = mixer_editor();

    editor.type_into("mixer-bus-name", "Music");
    editor.click("mixer-remove-bus");
    editor.settle_diagnostic("Stems");
    assert_eq!(editor.disk(MIXER_PATH), MIXER, "Stems still feeds Music");

    editor.type_into("mixer-bus-name", "Stems");
    editor.click("mixer-remove-bus");
    editor.settle("the bus goes", |editor| {
        !editor.shown("mixer-buses").contains("Stems")
    });
    let removed = editor.disk(MIXER_PATH);
    assert!(removed.contains("retired_buses"), "{removed}");
    assert!(removed.contains("replacement = \"Music\""), "{removed}");

    editor.click(UNDO);
    editor.settle("undo brings it back", |editor| {
        editor.shown("mixer-buses").contains("Stems")
    });
    assert_eq!(editor.disk(MIXER_PATH), MIXER);
    editor.stop();
}

#[test]
fn a_mixer_changed_outside_the_editor_is_not_overwritten() {
    let _turn = managed_session_turn();
    let mut editor = mixer_editor();
    let theirs = MIXER.replace("id = 2", "id = 7");
    editor.write_outside(MIXER_PATH, &theirs);

    editor.type_into("mixer-bus-new-name", "Voice");
    editor.click("mixer-add-bus");
    editor.settle_diagnostic("changed outside");
    assert_eq!(editor.disk(MIXER_PATH), theirs);

    editor.click(RELOAD);
    editor.settle("reload takes the file", |editor| {
        editor.shown(DIAGNOSTICS).is_empty()
    });
    editor.click("mixer-add-bus");
    editor.settle("the bus shows", |editor| {
        editor.shown("mixer-buses").contains("Voice")
    });
    assert!(editor.disk(MIXER_PATH).contains("id = 7"));
    editor.stop();
}

/// What a real editor does today: the route refuses bus paths, the window says
/// so, and nothing is written.
#[test]
fn a_refused_settings_edit_shows_and_leaves_the_window_usable() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(MIXER_WINDOW, |_| {});
    editor.settle("the mixer presents its buses", |editor| {
        editor.shown("mixer-buses").contains("Music")
    });
    editor.type_into("mixer-bus-new-name", "Voice");
    editor.click("mixer-add-bus");
    editor.settle("the refusal shows", |editor| {
        !editor.shown(DIAGNOSTICS).is_empty()
    });
    assert_eq!(editor.disk(MIXER_PATH), MIXER);
    editor.type_into("mixer-bus-new-name", "");
    editor.click("mixer-add-bus");
    editor.settle("a further command is answered", |editor| {
        editor.shown(DIAGNOSTICS).contains("name")
    });
    assert_eq!(editor.disk(MIXER_PATH), MIXER);
    editor.stop();
}
