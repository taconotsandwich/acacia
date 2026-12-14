//! The Clip Audition window as an editor runs it: opened, presented on a
//! canvas, and updated.

use acacia_editor_rs::json;

use crate::editor::Editor;
use crate::preview::NO_CLIP;

const WINDOW: &str = "acacia-audio.clip-audition";

/// The first update writes every binding that differs from the blank document,
/// so with no clip open the window says how to open one.
#[test]
fn an_update_with_no_clip_says_how_to_open_one() {
    let editor = Editor::new(|route, _| match route {
        acacia_editor_protocol::routes::api::EDITOR_APPLICATION_PLAY_MODE_STATE => Ok(json!("Edit")),
        _ => Err(format!("No route '{route}' in this editor")),
    })
    .with_panel_window();
    editor.call("windowOpen", json!(WINDOW));
    editor.call("windowPresent", json!({ WINDOW: 2 }));
    editor.call("windowVisibility", json!([WINDOW]));
    // The first update of a window that shows sets when the next one is due.
    editor.call("windowUpdate", json!(0.0));
    editor.call("windowUpdate", json!(1.0e9));
    assert_eq!(editor.bound("audition-clip").as_deref(), Some(NO_CLIP));
    assert_eq!(editor.bound("audition-quality-shown").as_deref(), Some("Balanced"));
}

#[test]
fn clicking_play_with_no_preview_worker_shows_why_in_audition_message() {
    use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

    let editor = Editor::new(|route, _| match route {
        acacia_editor_protocol::routes::api::EDITOR_APPLICATION_PLAY_MODE_STATE => Ok(json!("Edit")),
        _ => Err(format!("No route '{route}' in this editor")),
    })
    .with_panel_window();
    editor.call("windowOpen", json!(WINDOW));
    editor.call("windowPresent", json!({ WINDOW: 2 }));
    editor.call("windowVisibility", json!([WINDOW]));
    editor.call("windowUpdate", json!(0.0));

    editor.act(WINDOW, &[(UiEventId::Click.at(UiEventPhase::End), "audition-play")]);
    editor.call("windowUpdate", json!(1.0e9));

    assert_eq!(editor.bound("audition-clip").as_deref(), Some(NO_CLIP));
    assert_eq!(editor.bound("audition-message").as_deref(), Some(NO_CLIP));

    editor.act(WINDOW, &[(UiEventId::Click.at(UiEventPhase::End), "audition-stop")]);
    editor.call("windowUpdate", json!(2.0e9));
    assert_eq!(editor.bound("audition-message").as_deref(), Some(""));

    editor.act(WINDOW, &[(UiEventId::Click.at(UiEventPhase::End), "audition-loop")]);
    editor.call("windowUpdate", json!(3.0e9));
    assert_eq!(editor.bound("audition-message").as_deref(), Some(NO_CLIP));
}

#[test]
fn clicking_play_with_released_preview_shows_worker_message_even_without_clip() {
    use acacia_audio_session_editor::output::{PreviewOutput, set_preview_output};
    use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
    use acacia_editor_rs::{AssetPreviewAsset, AssetPreviewProvider, AssetPreviewRequest, AssetPreviewState};

    use crate::preview::AudioPreview;

    let project = tempfile::tempdir().unwrap();
    let wav_path = project.path().join("tone.wav");
    std::fs::write(&wav_path, crate::preview::tests::wav(48_000)).unwrap();

    let editor = Editor::new(|route, _| match route {
        acacia_editor_protocol::routes::api::EDITOR_APPLICATION_PLAY_MODE_STATE => Ok(json!("Edit")),
        _ => Err(format!("No route '{route}' in this editor")),
    })
    .with_panel_window();
    editor.inside(|| set_preview_output(PreviewOutput::Manual));

    let request = AssetPreviewRequest {
        request: 1,
        project: project.path().display().to_string(),
        asset: AssetPreviewAsset {
            id: "tone".to_owned(),
            path: "tone.wav".to_owned(),
            kind: "AudioClip".to_owned(),
            data_type: None,
            revision: "1".to_owned(),
        },
    };
    let provider = editor.inside(move || {
        let mut provider = AudioPreview::default();
        provider.open(&request).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !matches!(provider.poll(1).unwrap().state, AssetPreviewState::Ready { .. }) {
            assert!(std::time::Instant::now() < deadline, "preview did not become ready");
            std::thread::yield_now();
        }
        provider.release(1).unwrap();
        provider
    });

    editor.call("windowOpen", json!(WINDOW));
    editor.call("windowPresent", json!({ WINDOW: 2 }));
    editor.call("windowVisibility", json!([WINDOW]));
    editor.call("windowUpdate", json!(0.0));

    editor.act(WINDOW, &[(UiEventId::Click.at(UiEventPhase::End), "audition-play")]);
    let mut now = 1000.0;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while editor.bound("audition-message").as_deref() != Some(NO_CLIP) {
        assert!(
            std::time::Instant::now() < deadline,
            "expected NO_CLIP message, got {:?}",
            editor.bound("audition-message")
        );
        editor.call("windowUpdate", json!(now));
        now += 1000.0;
        std::thread::yield_now();
    }
    editor.inside(move || drop(provider));
}

#[test]
fn bindings_show_writes_bindings_and_rejects_retired_gui() {
    use crate::editor::with_panel_gui;
    use crate::media::controls::Bindings;

    let editor = Editor::new(|route, _| Err(format!("No route '{route}'"))).with_panel_window();
    let retired = editor.inside(|| {
        with_panel_gui(|gui| {
            Bindings::default()
                .show(gui, [("audition-clip", "clip.wav".to_owned())])
                .unwrap();
            gui.clone()
        })
    });
    assert_eq!(editor.bound("audition-clip").as_deref(), Some("clip.wav"));

    editor.call("windowRetire", json!("tests.audio-editor.panel"));
    let result = Bindings::default().show(&retired, [("audition-clip", "next.wav".to_owned())]);
    assert!(result.is_err(), "Bindings::show propagates retired GUI error");
}
