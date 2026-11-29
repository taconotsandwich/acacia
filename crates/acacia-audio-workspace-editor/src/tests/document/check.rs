//! The documents in testdata/audio-refused are documents the save checks
//! refuse. acacia-import's tests hold import and the runtime loader to the same
//! documents, so a refusal that lives only in the editor fails there, and a
//! data type checked here without a document there fails here.
//!
//! A folder there holds a document refused for the documents it names, which
//! its checks read from the open project; with none open here, they cannot run.
//! The rules they run are acacia-audio's, held there to the runtime.

use std::collections::BTreeSet;
use std::path::Path;

use acacia_audio_session_editor::document::DocumentCheck;

/// Each fixture document's file name, data type and text.
fn refused_fixtures() -> Vec<(String, String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/audio-refused");
    let mut fixtures = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|extension| extension == "acaciadata")
        })
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap();
            let header = toml::from_str::<toml::Table>(&text).unwrap();
            let data_type = header["type"].as_str().unwrap().to_owned();
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            (name, data_type, text)
        })
        .collect::<Vec<_>>();
    fixtures.sort();
    fixtures
}

#[test]
fn the_save_checks_refuse_every_refused_fixture() {
    crate::initialize_editor_registry();
    let checks = acacia_editor_protocol::editor_registry().entries::<DocumentCheck>();
    let fixtures = refused_fixtures();
    assert!(!fixtures.is_empty(), "no refused audio fixtures were found");
    for (name, data_type, text) in fixtures {
        // A check that needs the open project cannot run here and says so; that
        // is no refusal of the document.
        let refusals = checks
            .iter()
            .filter(|check| check.data_type == data_type)
            .flat_map(|check| (check.check)(&text))
            .filter(|diagnostic| {
                diagnostic.is_error() && !diagnostic.message.contains("could not be checked")
            })
            .collect::<Vec<_>>();
        assert!(!refusals.is_empty(), "the editor saves {name}");
    }
}

#[test]
fn every_checked_data_type_has_a_refused_fixture() {
    crate::initialize_editor_registry();
    let checks = acacia_editor_protocol::editor_registry().entries::<DocumentCheck>();
    let covered = refused_fixtures()
        .into_iter()
        .map(|(_, data_type, _)| data_type)
        .collect::<BTreeSet<_>>();
    let missing = checks
        .iter()
        .map(|check| check.data_type)
        .filter(|data_type| !covered.contains(*data_type))
        .collect::<BTreeSet<_>>();
    assert!(
        missing.is_empty(),
        "add a document of each that the editor refuses to testdata/audio-refused: {missing:?}"
    );
}
