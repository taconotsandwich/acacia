use super::*;
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;
use acacia_audio_session_editor::document::panels_for;

fn instrument(text: &str) -> Instrument {
    toml::from_str(text).unwrap()
}

#[test]
fn the_note_names_the_event_panel_that_edits_each_read_only_instrument() {
    crate::initialize_editor_registry();
    let titles: Vec<_> = panels_for(EVENT_DATA_TYPE)
        .iter()
        .map(|panel| panel.title)
        .collect();
    for (text, panel) in [
        (
            "type = \"playlist\"\n[root]\ntype = \"segment\"\nevent = \"one\"\nloop_count = 0\n",
            "Playlist",
        ),
        (
            "type = \"music_switch\"\nparameter = \"mood\"\ncases = []\n",
            "Transition Matrix",
        ),
        (
            "type = \"dialogue\"\narguments = []\nentries = []\n",
            "Dialogue",
        ),
    ] {
        let read_only = instrument(text);
        let note = read_only_note(&read_only).unwrap();
        assert!(
            note.ends_with(&format!("the {panel} panel edits it.")),
            "{note}"
        );
        assert!(titles.contains(&panel), "no event panel is titled {panel}");
    }
}

#[test]
fn an_instrument_the_panel_edits_carries_no_note() {
    for text in [
        "type = \"single\"\nclip = \"one\"\n",
        "type = \"snapshot\"\nsnapshot = \"quiet\"\n",
    ] {
        assert_eq!(read_only_note(&instrument(text)), None);
    }
}
