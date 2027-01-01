//! What the remote window says back, against the real service over loopback.

use super::super::tests::{Audio, TOKEN, run_until, service};
use super::AudioRemoteWindow;

#[test]
fn the_window_connects_where_it_is_told_and_lists_what_the_game_offers() {
    let mut window = AudioRemoteWindow::default();
    assert_eq!(window.controls_text(), "", "Nothing is listed before a report");

    window.address = "somewhere".to_owned();
    window.token = TOKEN.to_owned();
    assert_eq!(
        window.connect(),
        Err("'somewhere' is not an inspection endpoint or address:port.".to_owned())
    );

    let mut audio = Audio::new();
    let game = service(TOKEN);
    let address = game.local_addr().to_string();
    window.address = format!(" {address} ");
    assert_eq!(window.connect(), Ok(format!("Connecting to {address}.")));
    run_until(&mut window.session, &mut audio, &game, "the first report", |session| {
        session.observation().is_some()
    });

    let text = window.controls_text();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&"bus Music: -3 dB"), "{text}");
    assert!(lines.contains(&"bus Return: 0 dB"), "{text}");
}

mod window_tests {
    use acacia_audio_session_editor::document::MIXER_SETTINGS_PATH;
    use acacia_editor_protocol::routes::api;
    use acacia_editor_rs::{Value, json};

    use crate::editor::Editor;

    #[test]
    fn monitor_windows_and_shown_write_update_bindings_and_propagate_errors() {
        let editor = Editor::new(|route, _| match route {
            api::EDITOR_SESSION_SETTINGS_PAGE_GET_REVISION => Ok(json!("r1")),
            api::EDITOR_SESSION_ASSETS_SEARCH => Ok(json!({ "assets": [] })),
            api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => Ok(json!({ "playing": false })),
            _ => Err(format!("No route '{route}'")),
        })
        .with_file(MIXER_SETTINGS_PATH, "type = \"acacia.audio.audiomixersettings\"\n")
        .with_presenting();

        let windows = [
            ("acacia-audio.remote", "remote_status"),
            ("acacia-audio.analysis", "analysis_status"),
            ("acacia-audio.profiler", "profiler_status"),
            ("acacia-audio.capture", "recording_status"),
            ("acacia-audio.voice-graph", "voice_graph_status"),
        ];
        for (window, _) in windows {
            editor.call("windowOpen", json!(window));
        }
        let ids: Vec<&str> = windows.iter().map(|(id, _)| *id).collect();
        editor.call("windowVisibility", json!(ids));
        let mut present = serde_json::Map::new();
        for (window, _) in windows {
            present.insert(window.to_owned(), json!(1));
        }
        editor.call("windowPresent", Value::Object(present));
        editor.call("windowUpdate", json!(0.0));
        editor.call("windowUpdate", json!(200.0));

        for (window, key) in windows {
            assert!(
                editor.bound(key).is_some(),
                "expected '{window}' on_update and Shown::write to set '{key}'"
            );
        }

        editor.next_document_instance();
        editor.refuse_binding(Some("voice_graph_status"));
        std::thread::sleep(std::time::Duration::from_millis(260));
        editor.call("windowUpdate", json!(500.0));
        let snapshot = editor.call("windowSnapshot", Value::Null);
        let update_failures = snapshot["failures"].as_array().cloned().unwrap_or_default();
        assert!(!update_failures.is_empty(), "Shown::write propagates set_binding error");
    }

    #[test]
    fn initialize_editor_registry_installs_the_editor_registry() {
        crate::initialize_editor_registry();
        let registry = acacia_editor_protocol::editor_registry();
        assert!(
            registry
                .entries::<acacia_audio_session_editor::document::PanelRegistration>()
                .is_empty()
        );
    }
}
