//! The Clip Audition window over the preview it drives: nothing plays until it
//! is asked, and a reimport brings a new waveform.

use acacia_audio_editor::preview::{
    AuditionStatus, PreviewCounters, PreviewOutput, Transport, audition_status, preview_counters,
    set_preview_output,
};
use acacia_editor::panels::ASSET_PREVIEW;

use super::{bound, click, type_into};
use crate::audio_documents::{Documents, wav_of};
use crate::*;

const WINDOW: &str = "acacia-audio.clip-audition";
const CLIP: &str = "assets/rising.wav";
/// A minute, so that a voice outlives anything a test waits for.
const FRAMES: u32 = 48_000 * 60;

/// A mono clip that gets louder all the way, up to `level`, so that every part
/// of it looks different.
fn rising(level: f64) -> Vec<u8> {
    let mut bytes = wav_of(FRAMES);
    let data = bytes.len() - FRAMES as usize * 2;
    for (frame, sample) in bytes[data..].as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let swell = level * frame as f64 / f64::from(FRAMES);
        let side = if frame % 2 == 0 { 1.0 } else { -1.0 };
        *sample = ((swell * side * 32_767.0) as i16).to_le_bytes();
    }
    bytes
}

fn opened(editor: &Documents) -> (AuditionStatus, PreviewCounters) {
    editor
        .thread
        .handle()
        .with_services(|_| (audition_status(), preview_counters().read()))
        .unwrap()
}

/// Where the voice is, while there is one.
fn playing_at(editor: &Documents) -> Option<f64> {
    let (status, counters) = opened(editor);
    (status.transport == Transport::Playing && counters.voices == 1).then_some(status.position)
}

fn select_new_clip(editor: &mut Documents) -> String {
    std::fs::write(editor.project.path().join(CLIP), rising(0.5)).unwrap();
    editor
        .thread
        .handle()
        .with_session(|session| {
            let registered = session.register_asset(CLIP);
            assert!(registered.is_success(), "{registered:?}");
            let refreshed = session.refresh_assets();
            assert!(refreshed.is_success(), "{refreshed:?}");
            // First, or finishing the import would open a new preview under
            // the voice.
            let imported = session.import_asset(CLIP);
            assert!(imported.is_success(), "{imported:?}");
            let asset = session
                .snapshot()
                .assets
                .iter()
                .find(|asset| asset.path == CLIP)
                .unwrap_or_else(|| panic!("{CLIP} was not registered"))
                .id
                .clone();
            assert!(session.select_asset(&asset).is_success());
            asset
        })
        .unwrap()
}

#[test]
fn the_window_shows_the_open_clip_and_plays_it_only_when_asked() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(WINDOW, |_| {});
    editor
        .thread
        .handle()
        .with_services(|services| {
            set_preview_output(PreviewOutput::Manual);
            // Out of the leaf the window shows in: a preview needs the panel.
            assert!(services.dock().borrow_mut().float_panel(ASSET_PREVIEW));
        })
        .unwrap();
    editor.settle("the window waiting for a clip", |editor| {
        editor
            .shown("audition-clip")
            .contains("Asset Preview panel")
    });

    let asset = select_new_clip(&mut editor);
    editor.settle("the clip and its waveform", |editor| {
        editor.shown("audition-clip") == CLIP && !bound(editor, "audition-wave").is_empty()
    });
    let format = editor.shown("audition-format");
    for part in ["WAV", "60.000 s", "48000 Hz", "1 channel,", "rate 1,"] {
        assert!(format.contains(part), "{part} in {format}");
    }
    assert_eq!(editor.shown("audition-position"), "Stopped at 0.000 s");
    let (status, counters) = opened(&editor);
    assert_eq!(counters.auditions, 0, "Selecting plays nothing: {status:?}");
    assert!(counters.is_idle(), "{counters:?}");

    click(&mut editor, "audition-play");
    editor.settle("the clip playing", |editor| {
        editor.shown("audition-position").starts_with("Playing")
    });
    let (_, counters) = opened(&editor);
    assert_eq!(
        (counters.voices, counters.auditions),
        (1, 1),
        "{counters:?}"
    );
    assert_eq!(counters.devices, 0, "{counters:?}");

    // The view belongs to the window: it changes the path and not the voice.
    let whole = bound(&editor, "audition-wave");
    click(&mut editor, "audition-zoom-in");
    editor.settle("the view closer in", |editor| {
        bound(editor, "audition-wave") != whole
    });
    let closer = bound(&editor, "audition-wave");
    click(&mut editor, "audition-later");
    editor.settle("the view further along", |editor| {
        bound(editor, "audition-wave") != closer
    });
    click(&mut editor, "audition-fit");
    editor.settle("the whole clip again", |editor| {
        bound(editor, "audition-wave") == whole
    });

    type_into(&mut editor, "audition-seek-at", "30");
    click(&mut editor, "audition-seek");
    editor.settle("the voice moved", |editor| {
        playing_at(editor).is_some_and(|at| (30.0..40.0).contains(&at))
    });
    type_into(&mut editor, "audition-seek-at", "soon");
    click(&mut editor, "audition-seek");
    editor.settle("the time refused", |editor| {
        editor.shown("audition-message") == "'soon' is not a time."
    });

    // The selection marks the waveform, and looping it brings the voice back.
    type_into(&mut editor, "audition-from", "1");
    type_into(&mut editor, "audition-to", "2");
    click(&mut editor, "audition-select");
    editor.settle("the selection drawn", |editor| {
        !bound(editor, "audition-selection").is_empty()
    });
    click(&mut editor, "audition-loop");
    editor.settle("the voice in the loop", |editor| {
        editor
            .shown("audition-position")
            .contains("looping 1.000 to 2.000 s")
            && playing_at(editor).is_some_and(|at| (1.0..2.0).contains(&at))
    });
    click(&mut editor, "audition-loop");
    editor.settle("the loop gone", |editor| {
        !editor.shown("audition-position").contains("looping")
    });

    type_into(&mut editor, "audition-rate-value", "2");
    click(&mut editor, "audition-rate");
    editor.settle("the rate on the clip", |editor| {
        editor.shown("audition-format").contains("rate 2,")
    });
    type_into(&mut editor, "audition-tempo", "1.5");
    type_into(&mut editor, "audition-transpose", "-2");
    click(&mut editor, "audition-stretch");
    editor.settle("the stretch on the clip", |editor| {
        editor
            .shown("audition-format")
            .contains("tempo 1.5, transpose -2")
    });
    assert!(playing_at(&editor).is_some(), "{:?}", opened(&editor));

    click(&mut editor, "audition-pause");
    editor.settle("the voice paused", |editor| {
        opened(editor).0.transport == Transport::Paused
    });
    click(&mut editor, "audition-stop");
    editor.settle("the voice gone", |editor| {
        let (status, counters) = opened(editor);
        status.transport == Transport::Stopped && counters.is_idle()
    });

    // Other bytes under the same asset: a new preview, and new peaks for it.
    let before = opened(&editor).0.clip.unwrap().request;
    let quieter = bound(&editor, "audition-wave");
    std::fs::write(editor.project.path().join(CLIP), rising(0.125)).unwrap();
    editor
        .thread
        .handle()
        .with_session(move |session| {
            let reimported = session.reimport_asset(&asset);
            assert!(reimported.is_success(), "{reimported:?}");
        })
        .unwrap();
    editor.settle("the waveform of the new bytes", |editor| {
        let wave = bound(editor, "audition-wave");
        !wave.is_empty() && wave != quieter
    });
    let clip = opened(&editor).0.clip.unwrap();
    assert_ne!(clip.request, before, "A reimport opens a new preview");
    assert_eq!(clip.path, CLIP);
    editor.stop();
}
