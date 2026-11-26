//! Modulators through the event document in the running editor.

use super::*;

const LIST: &str = "sync-modulator-list";
const PROBLEMS: &str = "sync-modulator-problems";
const LIMITS: &str = "sync-modulator-limits";
const TARGET: &str = "sync-modulator-target";
const SOURCE: &str = "sync-modulator-source";
const ADD: &str = "sync-modulator-add";
const SET: &str = "sync-modulator-set";
const REMOVE: &str = "sync-modulator-remove";
const FREQUENCY: &str = "sync-modulator-frequency";
const KEY_BUS: &str = "sync-modulator-key-bus";

#[test]
fn modulators_are_authored_and_refuse_what_no_event_can_drive() {
    let _turn = managed_session_turn();
    let mut document = EventDocument::open();
    document.show_panel("Modulators");
    let opened = document.disk();

    // What no event can drive never reaches the file.
    for (target, reason) in [
        ("pitch", "not a target"),
        ("effect_param 8 LowPass 0 1", "slot 0..8"),
        ("effect_param 0 Limiter 1 1", "lookahead"),
        ("send_level Nowhere post_fader", "no bus 'Nowhere'"),
        ("effect_param 0 Custom 0 1", "registered effect"),
    ] {
        document.type_into(TARGET, target);
        document.click(ADD);
        document.settle_diagnostic(reason);
        assert_eq!(document.disk(), opened, "{target}");
    }

    // An LFO, and the fields follow the source.
    document.type_into(TARGET, "volume");
    document.type_into(FREQUENCY, "2.5");
    document.type_into("sync-modulator-min", "0.5");
    document.click(ADD);
    document.settle_shown(LIST, "0: lfo sine 2.5 Hz, 0.5 to 1 -> volume, multiply");
    assert_eq!(document.undo_label(), "Add Modulator");
    let lfo = document.disk();
    assert!(lfo.contains("# Footsteps on every surface."), "{lfo}");
    assert!(lfo.contains("frequency_hz = 2.5"), "{lfo}");
    assert!(EventDocument::visible(
        &document.editor,
        "sync-modulator-frequency-field"
    ));
    assert!(!EventDocument::visible(
        &document.editor,
        "sync-modulator-sustain-field"
    ));

    document.type_into(SOURCE, "ahdsr");
    document
        .editor
        .settle("the envelope's fields show", |editor| {
            EventDocument::visible(editor, "sync-modulator-sustain-field")
                && !EventDocument::visible(editor, "sync-modulator-frequency-field")
        });
    document.settle_shown(LIMITS, "sustain from 0 to 1");
    document.type_into("sync-modulator-sustain", "2");
    document.click(SET);
    document.settle_diagnostic("envelope duration/level");
    assert_eq!(document.disk(), lfo);
    document.type_into("sync-modulator-sustain", "0.5");
    document.click(SET);
    document.settle_shown(LIST, "0: ahdsr -> volume, multiply");
    assert_eq!(document.undo_label(), "Edit Modulator");
    let envelope = document.disk();

    // Undo brings the row and its source's fields back.
    document.click(UNDO);
    document.settle_disk(&lfo);
    document.settle_shown(LIST, "0: lfo sine 2.5 Hz");
    document.settle_shown(FREQUENCY, "2.5");
    document.editor.settle("the LFO's fields show", |editor| {
        EventDocument::visible(editor, "sync-modulator-frequency-field")
    });
    document.click(REDO);
    document.settle_disk(&envelope);

    // A send with nothing to scale is said, and saved.
    document.type_into(TARGET, "send_level Music pre_fader");
    document.click(SET);
    document.settle_shown(PROBLEMS, "no pre_fader send to Music");
    document.settle_diagnostic("no pre_fader send to Music");
    document.settle_shown(LIST, "send_level Music pre_fader");

    // The second row, then both gone.
    document.type_into(TARGET, "pan");
    document.type_into("sync-modulator-combination", "add");
    document.click(ADD);
    document.settle_shown(LIST, "1: ahdsr -> pan, add");
    document.type_into("sync-modulator-row", "0");
    document.settle_shown(TARGET, "send_level Music pre_fader");
    document.click(REMOVE);
    document.settle_shown(LIST, "0: ahdsr -> pan, add");
    document.settle_absent(PROBLEMS, "pre_fader");
    assert_eq!(document.undo_label(), "Remove Modulator");
    document.click(REMOVE);
    document.settle_absent(LIST, "ahdsr");
    assert!(!document.disk().contains("modulators"));
    document.stop();
}

#[test]
fn a_missing_sidechain_is_reported_while_a_declared_one_is_not() {
    let _turn = managed_session_turn();
    let mut document = EventDocument::open();
    document.show_panel("Modulators");
    document.type_into(SOURCE, "sidechain");
    document.type_into(KEY_BUS, "Music");
    document.click(ADD);
    document.settle_shown(LIST, "0: sidechain from Music, 0 to 1 -> volume, multiply");
    let declared = document.disk();
    assert!(declared.contains("key_bus = 1"), "{declared}");
    assert_eq!(document.shown(PROBLEMS), "");

    // A name that is no bus has no number to write.
    document.type_into(KEY_BUS, "Nowhere");
    document.click(SET);
    document.settle_diagnostic("no bus 'Nowhere'");
    assert_eq!(document.disk(), declared);

    // A number nothing declares saves, says so, and stays on the panel.
    document.type_into(KEY_BUS, "7");
    document.click(SET);
    document.settle_diagnostic("Key bus 7");
    document.settle_shown(PROBLEMS, "Key bus 7");
    document.settle_shown(LIST, "sidechain from 7");
    let missing = document.disk();
    assert!(missing.contains("key_bus = 7"), "{missing}");

    document.click(UNDO);
    document.settle_disk(&declared);
    document.settle_absent(PROBLEMS, "Key bus 7");
    document.settle_shown(KEY_BUS, "Music");
    document.click(REDO);
    document.settle_shown(PROBLEMS, "Key bus 7");
    document.settle_shown(KEY_BUS, "7");
    document.stop();
}
