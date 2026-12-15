//! The sound: imported into the project, heard from what the import baked, and
//! auditioned in the window that plays a clip on its own.

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_audio::stream::imported::parse_imported_audio;
use acacia_audio_media_editor::preview::{
    AuditionStatus, PreviewCounters, Transport, audition_status, preview_counters,
};
use acacia_core::AssetId;
use acacia_editor::panels::ASSET_PREVIEW;

use super::*;
use crate::audio_authoring::audio_event::stage::tone;

const AUDITION_WINDOW: &str = "acacia-audio.clip-audition";
/// A second of the sound.
const FRAMES: u32 = 48_000;

fn preview(flow: &Flow) -> (AuditionStatus, PreviewCounters) {
    flow.editor
        .thread
        .handle()
        .with_services(|_| (audition_status(), preview_counters().read()))
        .unwrap()
}

/// Bring the file into the project, keep what the import baked of it, and hear
/// that hold the level the file was written at.
pub(super) fn import(flow: &mut Flow) {
    let file = flow.editor.project.path().join(SOUND);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, tone(LEVEL, FRAMES)).unwrap();
    flow.editor
        .thread
        .handle()
        .with_session(|session| {
            let registered = session.register_asset(SOUND);
            assert!(registered.is_success(), "{registered:?}");
            let refreshed = session.refresh_assets();
            assert!(refreshed.is_success(), "{refreshed:?}");
            let imported = session.import_asset(SOUND);
            assert!(imported.is_success(), "{imported:?}");
        })
        .unwrap();

    let id: AssetId = flow.asset_id(SOUND).parse().unwrap();
    let baked = ProjectImportStore::open(flow.editor.project.path())
        .unwrap()
        .read_output(&ImportTarget::editor(), id)
        .unwrap()
        .expect("the import baked the sound");
    let baked = parse_imported_audio(&baked)
        .expect("the import's output is imported audio")
        .unwrap();
    flow.sound = baked.encoded.to_vec();

    let (mut stage, _) = flow.stage();
    play_on(&mut stage, "tone", "Master");
    assert_near(stage.rest(REST), LEVEL, "the sound the import baked");
}

/// Select the sound, see the window describe it, and play it until asked to stop.
pub(super) fn audition(flow: &mut Flow) {
    flow.editor
        .thread
        .handle()
        .with_services(|services| {
            // Out of the leaf the window shows in: a preview needs the panel.
            assert!(services.dock().borrow_mut().float_panel(ASSET_PREVIEW));
        })
        .unwrap();
    flow.visit(AUDITION_WINDOW, "audition-clip");
    let asset = flow.asset_id(SOUND);
    flow.editor
        .thread
        .handle()
        .with_session(move |session| assert!(session.select_asset(&asset).is_success()))
        .unwrap();
    flow.editor.settle("the window shows the sound", |editor| {
        editor.shown("audition-clip") == SOUND
    });
    let format = flow.editor.shown("audition-format");
    for part in ["WAV", "1.000 s", "48000 Hz", "1 channel,", "rate 1,"] {
        assert!(format.contains(part), "{part} in {format}");
    }
    assert_eq!(flow.editor.shown("audition-position"), "Stopped at 0.000 s");
    assert!(preview(flow).1.is_idle(), "selecting plays nothing");

    // Loop before playing so the voice outlasts everything the waits check.
    flow.editor.type_into("audition-from", "0.25");
    flow.editor.type_into("audition-to", "0.75");
    flow.editor.click("audition-select");
    flow.editor.click("audition-loop");
    flow.editor.settle("the sound looping", |editor| {
        editor.shown("audition-position").contains("looping 0.250 to 0.750 s")
            || !editor.shown("audition-message").is_empty()
    });
    assert!(
        flow.editor
            .shown("audition-position")
            .contains("looping 0.250 to 0.750 s"),
        "expected loop region before Play, got position {:?}, message {:?}",
        flow.editor.shown("audition-position"),
        flow.editor.shown("audition-message"),
    );
    flow.editor.click("audition-play");
    flow.editor.settle("the sound playing", |editor| {
        editor.shown("audition-position").starts_with("Playing") || !editor.shown("audition-message").is_empty()
    });
    let position = flow.editor.shown("audition-position");
    let message = flow.editor.shown("audition-message");
    assert!(
        position.starts_with("Playing") && position.contains("looping 0.250 to 0.750 s"),
        "expected audition playing in loop, got position {position:?}, message {message:?}",
    );
    let (status, counters) = preview(flow);
    assert_eq!(status.transport, Transport::Playing, "{status:?}");
    assert_eq!(
        (counters.voices, counters.auditions, counters.devices),
        (1, 1, 0),
        "{counters:?}"
    );

    flow.editor.click("audition-stop");
    let stopped = |flow: &Flow| {
        let (status, counters) = preview(flow);
        status.transport == Transport::Stopped && counters.is_idle()
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !stopped(flow) {
        assert!(
            std::time::Instant::now() < deadline,
            "the audition never stopped: {:?}",
            preview(flow)
        );
        run_until_idle(&mut flow.editor.app);
    }
}
