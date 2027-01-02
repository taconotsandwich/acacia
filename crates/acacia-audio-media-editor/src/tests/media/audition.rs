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
        acacia_editor_protocol::routes::api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => Ok(json!("Edit")),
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
    use acacia_ui_api::{UIEventId, UIEventPhase};

    let editor = Editor::new(|route, _| match route {
        acacia_editor_protocol::routes::api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => Ok(json!("Edit")),
        _ => Err(format!("No route '{route}' in this editor")),
    })
    .with_panel_window();
    editor.call("windowOpen", json!(WINDOW));
    editor.call("windowPresent", json!({ WINDOW: 2 }));
    editor.call("windowVisibility", json!([WINDOW]));
    editor.call("windowUpdate", json!(0.0));

    editor.act(WINDOW, &[(UIEventId::Click.at(UIEventPhase::End), "audition-play")]);
    editor.call("windowUpdate", json!(1.0e9));

    assert_eq!(editor.bound("audition-clip").as_deref(), Some(NO_CLIP));
    assert_eq!(editor.bound("audition-message").as_deref(), Some(NO_CLIP));

    editor.act(WINDOW, &[(UIEventId::Click.at(UIEventPhase::End), "audition-stop")]);
    editor.call("windowUpdate", json!(2.0e9));
    assert_eq!(editor.bound("audition-message").as_deref(), Some(""));

    editor.act(WINDOW, &[(UIEventId::Click.at(UIEventPhase::End), "audition-loop")]);
    editor.call("windowUpdate", json!(3.0e9));
    assert_eq!(editor.bound("audition-message").as_deref(), Some(NO_CLIP));
}

#[test]
fn clicking_play_with_released_preview_shows_worker_message_even_without_clip() {
    use acacia_audio_session_editor::output::{PreviewOutput, set_preview_output};
    use acacia_editor_rs::{AssetPreviewAsset, AssetPreviewProvider, AssetPreviewRequest, AssetPreviewState};
    use acacia_ui_api::{UIEventId, UIEventPhase};

    use crate::preview::AudioPreview;

    let project = tempfile::tempdir().unwrap();
    let wav_path = project.path().join("tone.wav");
    std::fs::write(&wav_path, crate::preview::tests::wav(48_000)).unwrap();

    let editor = Editor::new(|route, _| match route {
        acacia_editor_protocol::routes::api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => Ok(json!("Edit")),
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

    editor.act(WINDOW, &[(UIEventId::Click.at(UIEventPhase::End), "audition-play")]);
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
    assert_eq!(
        editor.call("windowSnapshot", json!(null))["open"]["tests.audio-editor.panel"]["repaints"],
        json!(0),
        "presentation binding writes wake through presentation batches, not declaration repaints"
    );

    editor.call("windowRetire", json!("tests.audio-editor.panel"));
    let result = Bindings::default().show(&retired, [("audition-clip", "next.wav".to_owned())]);
    assert!(result.is_err(), "Bindings::show propagates retired GUI error");
}

struct AuditionHarness {
    provider: Option<crate::preview::AudioPreview>,
    editor: Editor,
    project: tempfile::TempDir,
    next_request: u64,
    now: f64,
}

impl AuditionHarness {
    fn new() -> Self {
        use acacia_audio_session_editor::output::{PreviewOutput, set_preview_output};

        let project = tempfile::tempdir().unwrap();
        let editor = Editor::new(|route, _| match route {
            acacia_editor_protocol::routes::api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => Ok(json!("Edit")),
            _ => Err(format!("No route '{route}' in this editor")),
        })
        .with_panel_window();
        editor.inside(|| set_preview_output(PreviewOutput::Manual));
        let provider = editor.inside(crate::preview::AudioPreview::default);
        editor.call("windowOpen", json!(WINDOW));
        editor.call("windowPresent", json!({ WINDOW: 2 }));
        editor.call("windowVisibility", json!([WINDOW]));
        editor.call("windowUpdate", json!(0.0));
        editor.call("windowUpdate", json!(1000.0));
        Self {
            provider: Some(provider),
            editor,
            project,
            next_request: 0,
            now: 1000.0,
        }
    }

    fn write_wav(&self, path: &str, frames: u32, amplitude: i16) {
        let mut bytes = crate::preview::tests::wav(frames);
        if amplitude != 0 {
            let data = bytes.len() - frames as usize * 2;
            for frame in 0..frames as usize {
                let sample = if frame % 2 == 0 { amplitude } else { -amplitude };
                let at = data + frame * 2;
                bytes[at..at + 2].copy_from_slice(&sample.to_le_bytes());
            }
        }
        std::fs::write(self.project.path().join(path), bytes).unwrap();
    }

    fn open(&mut self, path: &str) -> u64 {
        use acacia_editor_rs::{AssetPreviewAsset, AssetPreviewProvider, AssetPreviewRequest, AssetPreviewState};

        self.next_request += 1;
        let request_id = self.next_request;
        let request = AssetPreviewRequest {
            request: request_id,
            project: self.project.path().display().to_string(),
            asset: AssetPreviewAsset {
                id: path.to_owned(),
                path: path.to_owned(),
                kind: "AudioClip".to_owned(),
                data_type: None,
                revision: "1".to_owned(),
            },
        };
        let mut provider = self.provider.take().unwrap();
        self.provider = Some(self.editor.inside(move || {
            provider.open(&request).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !matches!(
                provider.poll(request_id).unwrap().state,
                AssetPreviewState::Ready { .. }
            ) {
                assert!(std::time::Instant::now() < deadline, "preview did not become ready");
                std::thread::yield_now();
            }
            provider
        }));
        request_id
    }

    fn release(&mut self, request_id: u64) {
        use acacia_editor_rs::AssetPreviewProvider;

        let mut provider = self.provider.take().unwrap();
        self.provider = Some(self.editor.inside(move || {
            provider.release(request_id).unwrap();
            provider
        }));
    }

    fn update(&mut self) {
        self.now += 1000.0;
        self.editor.call("windowUpdate", json!(self.now));
    }

    fn status(&self) -> crate::preview::AuditionStatus {
        self.editor.inside(crate::preview::audition_status)
    }

    fn wait_status(
        &self,
        what: &str,
        mut ready: impl FnMut(&crate::preview::AuditionStatus) -> bool,
    ) -> crate::preview::AuditionStatus {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let status = self.status();
            if ready(&status) {
                return status;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for {what}: {status:?}"
            );
            std::thread::yield_now();
        }
    }

    fn wait_bound(&mut self, name: &str, what: &str, mut ready: impl FnMut(&str) -> bool) -> String {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            self.update();
            if let Some(value) = self.bound(name)
                && ready(&value)
            {
                return value;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for {what} on {name}: {:?}",
                self.bound(name)
            );
            std::thread::yield_now();
        }
    }

    fn type_text(&self, target: &'static str, text: &str) {
        self.editor.type_text(WINDOW, target, text);
    }

    fn click(&self, target: &'static str) {
        self.editor.click(WINDOW, target);
    }

    fn bound(&self, name: &str) -> Option<String> {
        self.editor.bound(name)
    }
}

impl Drop for AuditionHarness {
    fn drop(&mut self) {
        if let Some(provider) = self.provider.take() {
            if std::thread::panicking() {
                drop(provider);
            } else {
                self.editor.inside(move || drop(provider));
            }
        }
    }
}

#[test]
fn follow_loads_waveform_and_resets_state_across_clips() {
    let mut harness = AuditionHarness::new();
    harness.write_wav("tone.wav", 48_000 * 2, 0);
    harness.write_wav("pulse.wav", 48_000 * 2, 16_384);

    // Leave a note in the window before any clip is open so follow clears it.
    harness.click("audition-play");
    harness.update();
    assert_eq!(harness.bound("audition-message").as_deref(), Some(NO_CLIP));

    harness.open("tone.wav");
    let first_wave = harness.wait_bound("audition-wave", "first waveform", |wave| !wave.is_empty());
    assert!(first_wave.starts_with("M 0 "), "{first_wave}");
    assert_eq!(harness.bound("audition-clip").as_deref(), Some("tone.wav"));
    assert_eq!(harness.bound("audition-message").as_deref(), Some(""));
    assert!(
        !harness.bound("audition-playhead").unwrap_or_default().is_empty(),
        "playhead draws once clip waveform is followed"
    );

    harness.type_text("audition-from", "0.2");
    harness.type_text("audition-to", "0.8");
    harness.click("audition-select");
    harness.update();
    assert!(!harness.bound("audition-selection").unwrap_or_default().is_empty());

    let second = harness.open("pulse.wav");
    let second_wave = harness.wait_bound("audition-wave", "replacement waveform", |wave| {
        !wave.is_empty() && wave != first_wave
    });
    assert_ne!(second_wave, first_wave);
    assert_eq!(harness.bound("audition-clip").as_deref(), Some("pulse.wav"));
    assert_eq!(harness.bound("audition-selection").as_deref(), Some(""));

    harness.release(second);
    harness.wait_bound("audition-clip", "released clip", |clip| clip == NO_CLIP);
    assert_eq!(harness.bound("audition-wave").as_deref(), Some(""));
    assert_eq!(harness.bound("audition-playhead").as_deref(), Some(""));
}

#[test]
fn seek_updates_preview_position_and_rejects_invalid_time() {
    let mut harness = AuditionHarness::new();
    harness.write_wav("tone.wav", 48_000 * 4, 0);
    harness.open("tone.wav");
    harness.update();

    harness.type_text("audition-seek-at", "1.5");
    harness.click("audition-seek");
    let status = harness.wait_status("seek to 1.5 s", |status| status.position == 1.5);
    assert_eq!(status.settings.start, 1.5);
    harness.update();
    assert_eq!(
        harness.bound("audition-position").as_deref(),
        Some("Stopped at 1.500 s")
    );
    assert_eq!(harness.bound("audition-message"), None);

    harness.type_text("audition-seek-at", "not-a-time");
    harness.click("audition-seek");
    harness.update();
    assert_eq!(
        harness.bound("audition-message").as_deref(),
        Some("'not-a-time' is not a time.")
    );
    assert_eq!(harness.status().position, 1.5);

    harness.type_text("audition-seek-at", "2.25");
    harness.click("audition-seek");
    harness.wait_status("seek to 2.25 s", |status| status.position == 2.25);
    harness.update();
    assert_eq!(
        harness.bound("audition-position").as_deref(),
        Some("Stopped at 2.250 s")
    );
    assert_eq!(harness.bound("audition-message").as_deref(), Some(""));
}

#[test]
fn selection_updates_overlay_and_active_loop() {
    let mut harness = AuditionHarness::new();
    harness.write_wav("tone.wav", 48_000 * 4, 0);
    harness.open("tone.wav");
    harness.wait_bound("audition-wave", "waveform loaded", |wave| !wave.is_empty());

    harness.type_text("audition-from", "0.5");
    harness.type_text("audition-to", "1.5");
    harness.click("audition-select");
    harness.update();
    assert_eq!(
        harness.bound("audition-selection").as_deref(),
        Some("M 80.0 0 L 240.0 0 L 240.0 160 L 80.0 160 Z")
    );

    harness.click("audition-loop");
    harness.wait_status("loop on initial selection", |status| {
        status.settings.looped == Some(0.5..1.5)
    });
    harness.update();
    assert_eq!(
        harness.bound("audition-position").as_deref(),
        Some("Stopped at 0.500 s, looping 0.500 to 1.500 s")
    );

    harness.type_text("audition-from", "1.0");
    harness.type_text("audition-to", "2.0");
    harness.click("audition-select");
    harness.wait_status("active loop moved to selection", |status| {
        status.settings.looped == Some(1.0..2.0)
    });
    harness.update();
    assert_eq!(
        harness.bound("audition-selection").as_deref(),
        Some("M 160.0 0 L 320.0 0 L 320.0 160 L 160.0 160 Z")
    );
    assert_eq!(
        harness.bound("audition-position").as_deref(),
        Some("Stopped at 1.000 s, looping 1.000 to 2.000 s")
    );

    harness.click("audition-select-all");
    harness.wait_status("active loop widened to clip", |status| {
        status.settings.looped == Some(0.0..4.0)
    });
    harness.update();
    assert_eq!(harness.bound("audition-selection").as_deref(), Some(""));
    assert_eq!(
        harness.bound("audition-position").as_deref(),
        Some("Stopped at 1.000 s, looping 0.000 to 4.000 s")
    );
}

#[test]
fn rate_updates_preview_settings_and_rejects_invalid_rate() {
    let mut harness = AuditionHarness::new();
    harness.write_wav("tone.wav", 48_000 * 2, 0);
    harness.open("tone.wav");
    harness.update();

    harness.type_text("audition-rate-value", "1.75");
    harness.click("audition-rate");
    harness.wait_status("rate updated to 1.75", |status| status.settings.rate == 1.75);
    harness.update();
    let format = harness.bound("audition-format").unwrap();
    assert!(format.contains("rate 1.75"), "{format}");
    assert_eq!(harness.bound("audition-message"), None);

    harness.type_text("audition-rate-value", "fast");
    harness.click("audition-rate");
    harness.update();
    assert_eq!(
        harness.bound("audition-message").as_deref(),
        Some("'fast' is not a rate.")
    );
    assert_eq!(harness.status().settings.rate, 1.75);

    harness.type_text("audition-rate-value", "0.5");
    harness.click("audition-rate");
    harness.wait_status("rate updated to 0.5", |status| status.settings.rate == 0.5);
    harness.update();
    let format = harness.bound("audition-format").unwrap();
    assert!(format.contains("rate 0.5"), "{format}");
    assert_eq!(harness.bound("audition-message").as_deref(), Some(""));
}

#[test]
fn stretch_updates_preview_settings_and_rejects_invalid_input() {
    use acacia_audio::{AudioTimeStretchOptions, AudioTimeStretchQuality};

    let mut harness = AuditionHarness::new();
    harness.write_wav("tone.wav", 48_000 * 2, 0);
    harness.open("tone.wav");
    harness.update();

    harness.click("audition-quality");
    harness.update();
    assert_eq!(harness.bound("audition-quality-shown").as_deref(), Some("HighQuality"));

    harness.type_text("audition-tempo", "1.25");
    harness.type_text("audition-transpose", "-3");
    harness.click("audition-stretch");
    let expected = AudioTimeStretchOptions::default()
        .with_tempo(1.25)
        .with_transpose_semitones(-3.0)
        .with_quality(AudioTimeStretchQuality::HighQuality);
    harness.wait_status("stretch updated", |status| status.settings.stretch == expected);
    harness.update();
    let format = harness.bound("audition-format").unwrap();
    assert!(format.contains("tempo 1.25, transpose -3"), "{format}");
    assert_eq!(harness.bound("audition-message"), None);

    harness.type_text("audition-tempo", "slow");
    harness.click("audition-stretch");
    harness.update();
    assert_eq!(
        harness.bound("audition-message").as_deref(),
        Some("A tempo of 'slow' and '-3' semitones is not a time stretch.")
    );
    assert_eq!(harness.status().settings.stretch, expected);

    harness.type_text("audition-tempo", "0.75");
    harness.type_text("audition-transpose", "2");
    harness.click("audition-stretch");
    let next = AudioTimeStretchOptions::default()
        .with_tempo(0.75)
        .with_transpose_semitones(2.0)
        .with_quality(AudioTimeStretchQuality::HighQuality);
    harness.wait_status("stretch updated after error", |status| status.settings.stretch == next);
    harness.update();
    let format = harness.bound("audition-format").unwrap();
    assert!(format.contains("tempo 0.75, transpose 2"), "{format}");
    assert_eq!(harness.bound("audition-message").as_deref(), Some(""));
}

#[test]
fn shown_for_converts_seconds_to_frames_by_multiplying_sample_rate() {
    let mut harness = AuditionHarness::new();
    harness.write_wav("tone.wav", 48_000 * 4, 0);
    harness.open("tone.wav");
    harness.wait_bound("audition-wave", "waveform loaded", |wave| !wave.is_empty());

    harness.type_text("audition-seek-at", "2.0");
    harness.click("audition-seek");
    harness.type_text("audition-from", "0.5");
    harness.type_text("audition-to", "2.0");
    harness.click("audition-select");
    harness.wait_status("seek to 2.0 s", |status| status.position == 2.0);
    harness.update();

    assert_eq!(
        harness.bound("audition-playhead").as_deref(),
        Some("M 320.0 0 L 320.0 160")
    );
    assert_eq!(
        harness.bound("audition-selection").as_deref(),
        Some("M 80.0 0 L 320.0 0 L 320.0 160 L 80.0 160 Z")
    );
}

#[test]
fn presenting_audition_updates_does_not_request_declaration_repaint() {
    let mut harness = AuditionHarness::new();
    harness.write_wav("tone.wav", 48_000 * 2, 16_000);
    harness.open("tone.wav");
    harness.wait_bound("audition-wave", "waveform loaded", |wave| !wave.is_empty());

    harness.click("audition-play");
    harness.wait_bound("audition-position", "clip playing", |position| {
        position.starts_with("Playing")
    });
    harness.update();

    assert_eq!(
        harness.editor.call("windowSnapshot", json!(null))["open"][WINDOW]["repaints"],
        json!(0),
        "presentation binding updates must not bump window repaints"
    );
}
