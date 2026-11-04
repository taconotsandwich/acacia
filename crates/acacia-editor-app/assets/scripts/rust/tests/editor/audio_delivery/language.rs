//! Language documents: their variants round trip, and the report names what
//! each document lacks.

use super::*;

const WINDOW: &str = "acacia-audio.delivery";
const NEW_NAME: &str = "delivery-new-name";
const NEW_REFERENCE: &str = "delivery-new-reference";
const NEW_LANGUAGE: &str = "delivery-new-language";
const NEW_STATUS: &str = "delivery-status";
const STATUS: &str = "audio-doc-status";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const SAVE: &str = "audio-doc-save";
const RELOAD: &str = "audio-doc-reload";
const CLOSE: &str = "audio-doc-close";
const REFERENCE: &str = "language-reference";
const VARIANTS: &str = "language-variants";
const REPORT: &str = "language-report";
const REFRESH: &str = "language-refresh";

const CLIP: &str = "project://assets/step.wav";
const GONE: &str = "project://assets/gone.wav";
const LINE: &str = "assets/audio/line.acaciadata";
const OTHER: &str = "assets/audio/other.acaciadata";

fn create(editor: &mut Documents, name: &str, reference: &str) {
    type_into(editor, NEW_NAME, name);
    type_into(editor, NEW_REFERENCE, reference);
    click(editor, NEW_LANGUAGE);
}

fn save(editor: &mut Documents) {
    settle_on(editor, STATUS, "Unsaved changes");
    click(editor, SAVE);
    settle_on(editor, STATUS, "Saved");
}

#[test]
fn language_variants_round_trip_and_the_report_names_what_is_missing() {
    let _turn = managed_session_turn();
    let mut editor = Documents::package_window(WINDOW, |_| {});

    // A new document has to mean something the project holds.
    create(&mut editor, "line", GONE);
    settle_in(&mut editor, NEW_STATUS, "names no asset");
    assert!(!editor.project.path().join(LINE).exists());

    create(&mut editor, "other", CLIP);
    settle_on(&mut editor, REFERENCE, CLIP);
    settle_on(&mut editor, REPORT, "No document names a language yet.");
    type_into(&mut editor, VARIANTS, &format!("fr={CLIP}"));
    settle_on(
        &mut editor,
        REPORT,
        "Languages: fr\nEvery document names them all.",
    );
    save(&mut editor);
    click(&mut editor, CLOSE);

    // The report reads the other document from its file.
    create(&mut editor, "line", CLIP);
    settle_on(&mut editor, REFERENCE, CLIP);
    settle_on(
        &mut editor,
        REPORT,
        &format!("Languages: fr\n{LINE}: missing fr"),
    );

    // Both languages reach the file, and read back the same.
    let variants = format!("de={CLIP}, fr={CLIP}");
    type_into(&mut editor, VARIANTS, &variants);
    settle_on(
        &mut editor,
        REPORT,
        &format!("Languages: de, fr\n{OTHER}: missing de"),
    );
    save(&mut editor);
    let saved = disk(&editor, LINE);
    assert!(saved.contains("\"de\""), "{saved}");
    assert!(saved.contains("\"fr\""), "{saved}");
    click(&mut editor, RELOAD);
    settle_on(&mut editor, VARIANTS, &variants);

    // What could not import stops, at the field or at the save.
    for (text, why) in [
        (format!("de={CLIP}, de={CLIP}"), "duplicate language 'de'"),
        ("de".to_owned(), "is not language=reference"),
    ] {
        type_into(&mut editor, VARIANTS, &text);
        settle_in(&mut editor, DIAGNOSTICS, why);
        assert_eq!(editor.shown(STATUS), "Saved");
    }
    type_into(&mut editor, VARIANTS, &format!("de={GONE}"));
    settle_on(&mut editor, STATUS, "Unsaved changes");
    settle_in(&mut editor, REPORT, "names no asset");
    click(&mut editor, SAVE);
    settle_in(&mut editor, DIAGNOSTICS, "names no asset");
    assert_eq!(editor.shown(STATUS), "Unsaved changes");
    assert_eq!(disk(&editor, LINE), saved);
    click(&mut editor, RELOAD);
    settle_on(&mut editor, STATUS, "Saved");
    settle_on(&mut editor, VARIANTS, &variants);

    // A change elsewhere shows on request.
    std::fs::write(
        editor.project.path().join(OTHER),
        disk(&editor, OTHER).replace("fr", "de"),
    )
    .unwrap();
    click(&mut editor, REFRESH);
    settle_on(
        &mut editor,
        REPORT,
        &format!("Languages: de, fr\n{OTHER}: missing fr"),
    );

    // Opened again from the project, the document is what was saved.
    click(&mut editor, CLOSE);
    settle_on(&mut editor, NEW_NAME, "");
    open_asset(&mut editor, LINE);
    settle_on(&mut editor, VARIANTS, &variants);
    settle_on(&mut editor, STATUS, "Saved");
    editor.stop();
}
