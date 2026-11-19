//! Every audio document the editor refuses to save, held to import and to the
//! runtime loader. The fixtures in testdata/audio-refused are documents the
//! audio editor's save checks refuse, which acacia-audio-editor's tests check;
//! here each must fail to import and fail to load. A refusal that lives only in
//! the editor, or a data type that bakes without its runtime type's validation,
//! fails here.

use acacia_asset::ImporterSettings;
use acacia_audio::{
    AudioConversionProfile, AudioError, AudioEventDefinition, AudioLanguageVariants,
    AudioReflectSettings, AudioStateGroup, AudioSurfaceMaterial, MidiSamplerDocument, SnapshotData,
};
use acacia_core::{Asset, AssetId};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::*;

#[test]
fn import_and_the_runtime_refuse_what_the_audio_editor_refuses() {
    let fixtures = refused_fixtures();
    assert!(!fixtures.is_empty(), "no refused audio fixtures were found");
    let dir = tempfile::tempdir().unwrap();
    let mut accepted = Vec::new();
    for (name, text) in &fixtures {
        let header = toml::from_str::<toml::Table>(text).unwrap();
        let type_name = header["type"].as_str().unwrap();
        let source = dir.path().join(name);
        fs::write(&source, text).unwrap();
        let request = crate::test_support::execute_request(
            AssetId::new(),
            source.to_str().unwrap(),
            dir.path().join("cache").to_str().unwrap(),
            ImporterSettings::empty(),
        );
        if AcaciaDataImporter::for_packages(false, false, false, false, true)
            .execute(&request, &mut ())
            .is_ok()
        {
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

/// The fixtures, by file name.
fn refused_fixtures() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/audio-refused");
    let mut fixtures = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            (name, fs::read_to_string(&path).unwrap())
        })
        .collect::<Vec<_>>();
    fixtures.sort();
    fixtures
}

/// What the runtime loader makes of the document, had it baked unchecked: the
/// binary value of its serde form, read back as the loader reads it. `None`
/// for a type with no audio loader. A document whose source does not even
/// read as the type is refused too.
fn runtime_load(type_name: &str, text: &str) -> Option<Result<(), AudioError>> {
    Some(match type_name {
        AudioEventDefinition::TYPE_NAME => load(text, AudioEventDefinition::from_value),
        SnapshotData::TYPE_NAME => load(text, SnapshotData::from_value),
        AudioStateGroup::TYPE_NAME => load(text, AudioStateGroup::from_value),
        AudioSurfaceMaterial::TYPE_NAME => load(text, AudioSurfaceMaterial::from_value),
        AudioConversionProfile::TYPE_NAME => load(text, AudioConversionProfile::from_value),
        AudioLanguageVariants::TYPE_NAME => load(text, AudioLanguageVariants::from_value),
        AudioReflectSettings::TYPE_NAME => load(text, AudioReflectSettings::from_value),
        MidiSamplerDocument::TYPE_NAME => load(text, MidiSamplerDocument::from_value),
        _ => return None,
    })
}

fn load<T: Serialize + DeserializeOwned>(
    text: &str,
    from_value: fn(acacia_binary::Value) -> Result<T, AudioError>,
) -> Result<(), AudioError> {
    let document =
        toml::from_str::<T>(text).map_err(|error| AudioError::InvalidEvent(error.to_string()))?;
    from_value(acacia_binary::to_value(&document).unwrap()).map(drop)
}
