//! An event's overrides held to the events it starts, as those imported.

use std::collections::HashMap;

use acacia_asset::{ImportActionIdentity, ImportAssetDependency, ImporterSettings, hash_file};
use acacia_audio::AudioEventDefinition;
use acacia_audio_event_model::definition::AudioEventLoader;
use acacia_loader::{AssetLoader, LoadContext};

use super::*;

const SWITCH: &str = r#"
type = "acacia.audio.audioevent"
name = "music"
bus = "Master"
priority = 128
max_instances = 4
stealing = "none"

[[parameters]]
name = "surface"

[parameters.kind]
type = "labeled"
labels = ["grass", "stone"]
default = 0

[instrument]
type = "switch"
parameter = "surface"

[instrument.child.parameters]
weight = 0.5

[[instrument.cases]]
label = "grass"
event = "project://assets/grass.acaciadata"

[[instrument.cases]]
label = "stone"
event = "project://assets/stone.acaciadata"
"#;

/// A segment the switch starts, with a `weight` parameter or none.
fn segment(weighted: bool) -> String {
    let parameter = if weighted {
        "[[parameters]]\nname = \"weight\"\n\n[parameters.kind]\ntype = \"continuous\"\nmin = 0.0\nmax = 1.0\ndefault = 0.0\n\n"
    } else {
        ""
    };
    format!(
        "type = \"acacia.audio.audioevent\"\nname = \"segment\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n{parameter}[instrument]\ntype = \"programmer\"\nname = \"line\"\n"
    )
}

/// Each segment's imported object: its own import of `text`.
fn imported_segment(dir: &Path, name: &str, text: &str) -> (AssetId, std::path::PathBuf) {
    let source = dir.join(name);
    fs::write(&source, text).unwrap();
    let asset = AssetId::new();
    let request = acacia_import_test_support::requests::execute_request(
        asset,
        source.to_str().unwrap(),
        dir.join("cache").to_str().unwrap(),
        ImporterSettings::empty(),
    );
    let result = AcaciaDataImporter::test_with_packages(false, false, false, false, true)
        .execute(&request, &mut ())
        .unwrap();
    (asset, result.outputs[0].output_path.clone().into())
}

/// Import `SWITCH` beside segments taking or lacking `weight`. A segment with
/// no object has not imported yet.
fn import_switch(
    grass: Option<bool>,
    stone: Option<bool>,
) -> Result<AudioEventDefinition, AssetRegistryError> {
    let dir = tempfile::tempdir().unwrap();
    let mut dependencies = Vec::new();
    let mut objects = HashMap::new();
    for (name, weighted) in [("grass", grass), ("stone", stone)] {
        let reference = format!("project://assets/{name}.acaciadata");
        let (id, object) = match weighted {
            Some(weighted) => {
                let (id, object) = imported_segment(
                    dir.path(),
                    &format!("{name}.acaciadata"),
                    &segment(weighted),
                );
                (id, Some(object))
            }
            None => (AssetId::new(), None),
        };
        let digest = object.as_deref().map(|path| hash_file(path).unwrap());
        dependencies.push(ImportAssetDependency::new(id, digest, vec![reference]).unwrap());
        if let Some(object) = object {
            objects.insert(id, object);
        }
    }
    let source = dir.path().join("music.acaciadata");
    fs::write(&source, SWITCH).unwrap();
    let asset = AssetId::new();
    let base = acacia_import_test_support::requests::execute_request(
        asset,
        source.to_str().unwrap(),
        dir.path().join("cache").to_str().unwrap(),
        ImporterSettings::empty(),
    );
    let identity = ImportActionIdentity::new(
        base.identity().primary().clone(),
        Vec::new(),
        dependencies,
        base.settings().clone(),
        base.target().clone(),
        base.importer().clone(),
    )
    .unwrap();
    let request = ImportExecuteRequest::new(
        identity,
        base.source_path(),
        base.output_dir(),
        base.asset_root(),
    )
    .unwrap()
    .with_dependency_objects(objects)
    .unwrap();
    let result = AcaciaDataImporter::test_with_packages(false, false, false, false, true)
        .execute(&request, &mut ())?;
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    Ok(AudioEventLoader
        .load(&bytes, &mut LoadContext::new(asset))
        .unwrap())
}

#[test]
fn an_override_a_started_event_lacks_is_refused_on_its_field() {
    let error = import_switch(Some(true), Some(false)).unwrap_err();
    assert_eq!(
        error.import_field(),
        Some("instrument.child.parameters"),
        "{error}"
    );
    let message = error.to_string();
    assert!(
        message.contains("project://assets/stone.acaciadata cannot take the override 'weight'"),
        "{message}"
    );
    assert!(
        message.contains("unknown event parameter override"),
        "{message}"
    );
    assert!(!message.contains("grass"), "{message}");
}

#[test]
fn an_override_every_started_event_takes_imports() {
    let switch = import_switch(Some(true), Some(true)).unwrap();
    assert_eq!(switch.name, "music");
}

#[test]
fn a_started_event_not_imported_yet_is_left_to_its_own_import() {
    import_switch(Some(true), None).unwrap();
}
