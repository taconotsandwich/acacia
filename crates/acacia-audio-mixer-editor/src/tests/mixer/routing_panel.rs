//! The verdict the routing page shows while a field is typed into.

use super::{ATTACK, BUS, KEY_BUS, RATIO, RELEASE, RoutingPanel, THRESHOLD};

const MIXER: &str = "type = \"acacia.audio.audiomixersettings\"\n\n\
     [[buses]]\nname = \"Music\"\nid = 1\n\n[[buses]]\nname = \"Voice\"\nid = 2\n";

#[test]
fn a_sidechain_field_checks_the_sidechain_it_feeds() {
    let mut panel = RoutingPanel::default();
    panel.inputs.insert(BUS.to_string(), "Music".to_string());
    panel.inputs.insert(KEY_BUS.to_string(), "Voice".to_string());
    for id in [KEY_BUS, THRESHOLD, RATIO, ATTACK, RELEASE] {
        assert_eq!(panel.check_of(MIXER, id), "Set sidechain of bus Music: valid.", "{id}");
    }
    panel.inputs.insert(RATIO.to_string(), "steep".to_string());
    assert_eq!(panel.check_of(MIXER, THRESHOLD), "'steep' is not a ratio.");
}

/// What is typed is kept, and the page shows the verdict on the command the
/// field feeds.
#[test]
fn typing_a_route_shows_its_verdict() {
    use acacia_audio_session_editor::catalog::{MIXER_CATEGORY, MIXER_DATA_TYPE};
    use acacia_audio_session_editor::document::{DocumentSession, MIXER_SETTINGS_PATH};

    use super::{CHECK, PARENT};
    use crate::editor::{Action, Assets, Editor, act_on, panel};

    let editor = Editor::over(&Assets::default())
        .with_file(MIXER_SETTINGS_PATH, MIXER)
        .with_panel_window();
    editor.inside(|| {
        let mut document =
            DocumentSession::open_settings(MIXER_CATEGORY, MIXER_SETTINGS_PATH, MIXER_DATA_TYPE).unwrap();
        let actions = [Action::typed(BUS, "Music"), Action::typed(PARENT, "Voice")];
        act_on(
            &mut *panel(MIXER_DATA_TYPE, "acacia-audio.mixer.routing"),
            &mut document,
            &actions,
        )
        .unwrap();
    });
    assert_eq!(editor.shown(CHECK).as_deref(), Some("Route bus Music: valid."));
}
