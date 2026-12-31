//! Every audio document the editor refuses to save, held to import and to the
//! runtime loader. The fixtures in testdata/audio-refused are documents the
//! audio editor's save checks refuse, which acacia-audio-editor's tests check;
//! here each must fail to import and fail to load. A refusal that lives only in
//! the editor, or a data type that bakes without its runtime type's validation,
//! fails here.
//!
//! A folder there holds a document whose refusal needs the documents it names,
//! named after the folder, beside those documents: the assets of one project.
//! It must fail to import in that project once the others have imported. The
//! runtime refuses it only at Play, when it starts what it names, so no loader
//! is held to it.

use std::path::PathBuf;

use acacia_asset::ImporterSettings;
use acacia_audio_core::AudioError;
use acacia_audio_event_model::AudioEvent;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::schema::{
    AudioConversionProfile, AudioLanguageVariants, AudioLanguageVariantsDefinition, AudioStateGroup,
    MidiSamplerDocument,
};
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_spatial::schema::{AudioReflectSettings, AudioSurfaceMaterial, AudioSurfaceMaterialDefinition};
use acacia_core::{Asset, AssetId};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::project::Project;
use super::*;

#[test]
fn import_and_the_runtime_refuse_what_the_audio_editor_refuses() {
    let fixtures = refused_documents();
    assert!(!fixtures.is_empty(), "no refused audio fixtures were found");
    let dir = tempfile::tempdir().unwrap();
    let mut accepted = Vec::new();
    for (name, text) in &fixtures {
        let header = toml::from_str::<toml::Table>(text).unwrap();
        let type_name = header["type"].as_str().unwrap();
        let source = dir.path().join(name);
        fs::write(&source, text).unwrap();
        let request = acacia_import_test_support::requests::execute_request(
            AssetId::new(),
            source.to_str().unwrap(),
            dir.path().join("cache").to_str().unwrap(),
            ImporterSettings::empty(),
        );
        if importer().execute(&request).is_ok() {
            accepted.push(format!("{name}: imported"));
        }
        match runtime_load(type_name, text) {
            Some(Ok(())) => accepted.push(format!("{name}: loaded")),
            Some(Err(_)) => {}
            None => accepted.push(format!("{name}: {type_name} has no runtime loader here")),
        }
    }
    assert!(
        accepted.is_empty(),
        "documents the audio editor refuses got through:\n{}",
        accepted.join("\n")
    );
}

#[test]
fn import_refuses_what_the_audio_editor_refuses_for_the_documents_it_names() {
    let projects = refused_projects();
    assert!(!projects.is_empty(), "no refused audio projects were found");
    let mut accepted = Vec::new();
    for (name, documents) in &projects {
        let refused = format!("{name}.acaciadata");
        assert!(
            documents.iter().any(|(document, _)| *document == refused),
            "{name} holds no {refused}"
        );
        let mut project = Project::new(
            documents
                .iter()
                .map(|(document, text)| (document.as_str(), text.as_str())),
        );
        project.import_all_but(&refused);
        if project.import(&refused).is_ok() {
            accepted.push(format!("{name}: imported"));
        }
    }
    assert!(
        accepted.is_empty(),
        "documents the audio editor refuses got through:\n{}",
        accepted.join("\n")
    );
}

fn refused_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/audio-refused")
}

/// The texts of the files of `dir`, by file name.
fn read_files(dir: &Path) -> Vec<(String, String)> {
    let mut files = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .map(|path| {
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            (name, fs::read_to_string(&path).unwrap())
        })
        .collect::<Vec<_>>();
    files.sort();
    files
}

/// The fixtures refused on their own, by file name.
fn refused_documents() -> Vec<(String, String)> {
    read_files(&refused_dir())
}

/// The fixtures refused for the documents they name, by folder name, with the
/// documents of each.
fn refused_projects() -> Vec<(String, Vec<(String, String)>)> {
    let mut projects = fs::read_dir(refused_dir())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .map(|path| {
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            (name, read_files(&path))
        })
        .collect::<Vec<_>>();
    projects.sort();
    projects
}

/// What the runtime loader makes of the document, had it baked unchecked: the
/// binary value of its serde form, read back as the loader reads it. `None`
/// for a type with no audio loader. A document whose source does not even
/// read as the type is refused too.
fn runtime_load(type_name: &str, text: &str) -> Option<Result<(), AudioError>> {
    Some(match type_name {
        AudioEvent::TYPE_NAME => load(text, AudioEventDefinition::from_value),
        AudioSnapshot::TYPE_NAME => load(text, acacia_audio_mixer::engine::snapshot_from_value),
        AudioStateGroup::TYPE_NAME => load(text, AudioStateGroup::from_value),
        AudioSurfaceMaterial::TYPE_NAME => load(text, AudioSurfaceMaterialDefinition::from_value),
        AudioConversionProfile::TYPE_NAME => load(text, AudioConversionProfile::from_value),
        AudioLanguageVariants::TYPE_NAME => load(text, AudioLanguageVariantsDefinition::from_value),
        AudioReflectSettings::TYPE_NAME => load(text, acacia_audio_spatial::engine::reflect_settings_from_value),
        MidiSamplerDocument::TYPE_NAME => load(text, MidiSamplerDocument::from_value),
        _ => return None,
    })
}

fn load<T: Serialize + DeserializeOwned>(
    text: &str,
    from_value: fn(acacia_binary::Value) -> Result<T, AudioError>,
) -> Result<(), AudioError> {
    let document = toml::from_str::<T>(text).map_err(|error| AudioError::InvalidEvent(error.to_string()))?;
    from_value(acacia_binary::to_value(&document).unwrap()).map(drop)
}
