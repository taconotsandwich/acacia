//! Mixer commands as plans, which need no editor. `audio_documents` applies
//! them through the settings journal.

use acacia_bindgen::audio_bus_gen::AudioBusEntry;

use crate::mixer::{plan_add_bus, plan_remove_bus, plan_rename_bus, plan_set_volume};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::FieldEdit;

#[path = "mixer/bus_bindings.rs"]
mod bus_bindings;
#[path = "mixer/concurrency.rs"]
mod concurrency;
#[path = "mixer/console.rs"]
mod console;
#[path = "mixer/hdr.rs"]
mod hdr;
#[path = "mixer/output.rs"]
mod output;
#[path = "mixer/rack.rs"]
mod rack;
#[path = "mixer/routing.rs"]
mod routing;
#[path = "mixer/snapshot.rs"]
mod snapshot;
#[path = "mixer/state_group.rs"]
mod state_group;

const MIXER: &str = r#"type = "AudioMixerSettings"

[master]
volume_db = 0.0

[[buses]]
name = "Music"
id = 1

[[buses]]
name = "Stems"
id = 2
parent = "Music"

[[buses]]
name = "SFX"
id = 3

[[sends]]
source = "SFX"
target = "Music"
level = 0.5
"#;

fn set(path: &str, value: &str) -> FieldEdit {
    FieldEdit::set(path, value)
}

fn resolved() -> Vec<AudioBusEntry> {
    [("Master", 0), ("Music", 1), ("Stems", 2), ("SFX", 3)]
        .into_iter()
        .map(|(name, id)| AudioBusEntry {
            name: name.to_string(),
            id,
        })
        .collect()
}

#[test]
fn a_new_bus_takes_an_unused_id_under_master() {
    assert_eq!(
        plan_add_bus(MIXER, "Voice").unwrap(),
        vec![
            FieldEdit::Add {
                path: "buses".into()
            },
            set("buses[3].name", "Voice"),
            set("buses[3].id", "4"),
            set("buses[3].parent", "Master"),
        ]
    );
}

#[test]
fn a_new_bus_cannot_take_a_name_the_mixer_refuses() {
    assert!(
        plan_add_bus(MIXER, "Music")
            .unwrap_err()
            .contains("duplicate")
    );
    assert!(
        plan_add_bus(MIXER, "Master")
            .unwrap_err()
            .contains("reserved")
    );
    assert!(plan_add_bus(MIXER, "").unwrap_err().contains("empty"));
}

#[test]
fn a_file_without_buses_refuses_rather_than_writing_an_inline_array() {
    let bare = "type = \"AudioMixerSettings\"\n";
    assert!(
        plan_add_bus(bare, "Voice")
            .unwrap_err()
            .contains("[[buses]]")
    );
    assert!(
        plan_rename_bus(bare, "Music", "Score")
            .unwrap_err()
            .contains("[[buses]]")
    );
    assert!(load_mixer(bare).is_ok());
}

#[test]
fn volume_goes_to_the_named_bus_or_to_master() {
    assert_eq!(
        plan_set_volume(MIXER, "SFX", -6.0).unwrap(),
        vec![set("buses[2].volume_db", "-6")]
    );
    assert_eq!(
        plan_set_volume(MIXER, "Master", -3.0).unwrap(),
        vec![set("master.volume_db", "-3")]
    );
    assert!(
        plan_set_volume(MIXER, "Nope", 0.0)
            .unwrap_err()
            .contains("Nope")
    );
    assert!(
        plan_set_volume(MIXER, "SFX", f32::NAN)
            .unwrap_err()
            .contains("finite")
    );
}

#[test]
fn a_rename_reaches_every_field_of_the_mixer_that_names_the_bus() {
    assert_eq!(
        plan_rename_bus(MIXER, "Music", "Score").unwrap(),
        vec![
            set("buses[0].name", "Score"),
            set("buses[1].parent", "Score"),
            set("sends[0].target", "Score"),
        ]
    );
    assert!(
        plan_rename_bus(MIXER, "Music", "SFX")
            .unwrap_err()
            .contains("duplicate")
    );
}

#[test]
fn a_removed_bus_retires_its_id_to_where_it_fed() {
    let text = format!("{MIXER}\n[[buses]]\nname = \"Solo\"\nid = 4\nparent = \"SFX\"\n");
    let mut buses = resolved();
    buses.push(AudioBusEntry {
        name: "Solo".to_string(),
        id: 4,
    });
    assert_eq!(
        plan_remove_bus(&text, &buses, "Solo").unwrap(),
        vec![
            FieldEdit::Remove {
                path: "buses".into(),
                index: 3,
            },
            FieldEdit::Add {
                path: "retired_buses".into(),
            },
            set("retired_buses[0].id", "4"),
            set("retired_buses[0].name", "Solo"),
            set("retired_buses[0].replacement", "SFX"),
        ]
    );
}

#[test]
fn a_bus_still_named_elsewhere_in_the_mixer_is_not_removed() {
    let buses = resolved();
    assert!(
        plan_remove_bus(MIXER, &buses, "Music")
            .unwrap_err()
            .contains("the parent of 'Stems'")
    );
    assert!(
        plan_remove_bus(MIXER, &buses, "SFX")
            .unwrap_err()
            .contains("a send")
    );
    assert!(
        plan_remove_bus(MIXER, &buses, "Master")
            .unwrap_err()
            .contains("declares no bus")
    );
}
