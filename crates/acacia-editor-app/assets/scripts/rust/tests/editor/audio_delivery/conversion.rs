//! A conversion profile's panel over a real document, and creating one.

use super::*;
use crate::audio_documents::AUDIO_WINDOW;

const PATH: &str = "assets/audio/speech.acaciadata";
const DOC_STATUS: &str = "audio-doc-status";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const SAVE: &str = "audio-doc-save";
const RELOAD: &str = "audio-doc-reload";
const NEXT_PANEL: &str = "audio-doc-next-panel";
const SOURCE: &str = "audio-source-text";
const NAME: &str = "conversion-name";
const TARGET: &str = "conversion-target";
const CODEC: &str = "conversion-codec";
const CHANNELS: &str = "conversion-channels";
const SAMPLE_RATE: &str = "conversion-sample-rate";
const QUALITY: &str = "conversion-quality";
const REMOVE: &str = "conversion-remove-target";
const TARGETS: &str = "conversion-targets";

fn save(editor: &mut Documents) {
    settle_on(editor, DOC_STATUS, "Unsaved changes");
    click(editor, SAVE);
    settle_on(editor, DOC_STATUS, "Saved");
}

#[test]
fn the_conversion_panel_round_trips_and_refuses_what_cannot_encode() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    open_asset(&mut editor, PATH);
    settle_on(&mut editor, NAME, "speech");
    settle_on(&mut editor, CODEC, "Opus");
    settle_on(&mut editor, QUALITY, "0.75");
    settle_in(
        &mut editor,
        TARGETS,
        "web: Opus, source channels, source rate, quality 0.75",
    );
    let saved = disk(&editor, PATH);

    // What the importer cannot encode stops at the field: the draft stays.
    for (id, text, why) in [
        (CHANNELS, "3", "opus holds at most two"),
        (CODEC, "Vorbis", "vorbis has no encoder"),
        (SAMPLE_RATE, "44100", "opus cannot encode 44100 Hz"),
    ] {
        type_into(&mut editor, id, text);
        settle_in(&mut editor, DIAGNOSTICS, why);
        assert_eq!(editor.shown(DOC_STATUS), "Saved");
        assert_eq!(disk(&editor, PATH), saved);
    }
    type_into(&mut editor, CODEC, "Opus");
    type_into(&mut editor, SAMPLE_RATE, "");
    settle_on(&mut editor, DIAGNOSTICS, "");

    // The profile's settings and a target's override both reach the file, and
    // read back the same.
    type_into(&mut editor, CHANNELS, "2");
    settle_on(&mut editor, CHANNELS, "2");
    save(&mut editor);
    assert!(disk(&editor, PATH).contains("channels = 2"));

    type_into(&mut editor, TARGET, "web");
    type_into(&mut editor, CODEC, "Qoa");
    let web = "web: Qoa, 2 channels, source rate, quality 0.75 (override)";
    settle_in(&mut editor, TARGETS, web);
    settle_in(
        &mut editor,
        TARGETS,
        "windows: Opus, 2 channels, source rate, quality 0.75",
    );
    save(&mut editor);
    let on_disk = disk(&editor, PATH);
    assert!(on_disk.contains("\"web\""), "{on_disk}");
    assert!(on_disk.contains("\"Qoa\""), "{on_disk}");
    click(&mut editor, RELOAD);
    settle_on(&mut editor, CODEC, "Qoa");
    settle_in(&mut editor, TARGETS, web);

    // A target refuses what the profile would, and only a build target can be named.
    type_into(&mut editor, CODEC, "Vorbis");
    settle_in(&mut editor, DIAGNOSTICS, "vorbis has no encoder");
    type_into(&mut editor, TARGET, "playstation");
    settle_in(
        &mut editor,
        DIAGNOSTICS,
        "'playstation' is not a build target",
    );
    assert_eq!(disk(&editor, PATH), on_disk);

    // Removing the override takes the target back to the profile.
    type_into(&mut editor, TARGET, "web");
    click(&mut editor, REMOVE);
    settle_in(
        &mut editor,
        TARGETS,
        "web: Opus, 2 channels, source rate, quality 0.75",
    );
    save(&mut editor);
    assert!(!disk(&editor, PATH).contains("\"web\""));

    // Cancelling an edit is reloading the file: nothing reaches it.
    let kept = disk(&editor, PATH);
    type_into(&mut editor, TARGET, "");
    type_into(&mut editor, QUALITY, "0.25");
    settle_on(&mut editor, DOC_STATUS, "Unsaved changes");
    assert_eq!(disk(&editor, PATH), kept);
    click(&mut editor, RELOAD);
    settle_on(&mut editor, DOC_STATUS, "Saved");
    settle_on(&mut editor, QUALITY, "0.75");
    assert_eq!(disk(&editor, PATH), kept);

    // The source panel goes through the same check.
    click(&mut editor, NEXT_PANEL);
    settle_in(&mut editor, SOURCE, "speech");
    let refused = kept.replace(
        "targets = []",
        "targets = [{ target = \"playstation\", settings = { codec = \"Opus\" } }]",
    );
    assert_ne!(refused, kept);
    type_into(&mut editor, SOURCE, &refused);
    click(&mut editor, SAVE);
    settle_in(
        &mut editor,
        DIAGNOSTICS,
        "'playstation' is not a build target",
    );
    assert_eq!(editor.shown(DOC_STATUS), "Unsaved changes");
    assert_eq!(disk(&editor, PATH), kept);
    editor.stop();
}

#[test]
fn the_delivery_window_creates_a_profile_and_opens_it() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window("acacia-audio.delivery", |_| {});
    click(&mut editor, "delivery-new-profile");
    settle_in(&mut editor, "delivery-status", "is not a document name");
    type_into(&mut editor, "delivery-new-name", "ambience");
    click(&mut editor, "delivery-new-profile");
    settle_on(&mut editor, NAME, "ambience");
    settle_on(&mut editor, CODEC, "Opus");
    settle_on(&mut editor, DOC_STATUS, "Saved");
    let created = disk(&editor, "assets/audio/ambience.acaciadata");
    assert!(
        created.starts_with("type = \"acacia.audio.audioconversionprofile\""),
        "{created}"
    );
    editor.stop();
}
