//! Language documents through the `.acaciadata` importer.

use std::fs;

use acacia_asset::{
    ImportActionIdentity, ImportAssetDependency, ImportExecuteRequest, ImporterSettings,
};
use acacia_audio_event_model::schema::AudioLanguageVariantsLoader;
use acacia_core::{Asset, AssetId};
use acacia_loader::{AssetLoader, LoadContext};

use super::*;

const DOCUMENT: &str = r#"
type = "acacia.audio.audiolanguagevariants"
reference = "project://assets/line_en.wav"

[[variants]]
language = "de"
reference = "project://assets/line_de.wav"

[[variants]]
language = "fr"
reference = "project://assets/line_fr.wav"
"#;

#[test]
fn a_document_bakes_its_references_to_ids_for_the_runtime_loader() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("line.acaciadata");
    fs::write(&source, DOCUMENT).unwrap();
    let importer = DocumentImporter::<AudioLanguageVariants>::new();
    assert_eq!(importer.type_name(), AudioLanguageVariants::TYPE_NAME);

    let path = source.to_str().unwrap();
    let parse = || AcaciaDataSource::parse(path, DOCUMENT).unwrap();
    let references = importer.references(parse()).unwrap();
    assert_eq!(references.len(), 3);

    let (english, german, french) = (AssetId::new(), AssetId::new(), AssetId::new());
    let asset = AssetId::new();
    let base = acacia_import_test_support::requests::execute_request(
        asset,
        source.to_str().unwrap(),
        dir.path().join("cache").to_str().unwrap(),
        ImporterSettings::empty(),
    );
    let dependencies = [
        (english, "project://assets/line_en.wav"),
        (german, "project://assets/line_de.wav"),
        (french, "project://assets/line_fr.wav"),
    ]
    .map(|(id, reference)| {
        ImportAssetDependency::new(id, None, vec![reference.to_string()]).unwrap()
    })
    .to_vec();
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
    .unwrap();

    let result = importer.execute(&request, parse()).unwrap();
    let output = &result.outputs[0];
    assert_eq!(output.type_name, AudioLanguageVariants::TYPE_NAME);
    assert_eq!(output.dependencies.len(), 3);
    for id in [english, german, french] {
        assert!(output.dependencies.contains(&id));
    }

    let baked = AudioLanguageVariantsLoader
        .load(
            &fs::read(&output.output_path).unwrap(),
            &mut LoadContext::new(asset),
        )
        .unwrap();
    assert_eq!(baked.reference_for(None), english.to_string());
    assert_eq!(baked.reference_for(Some("de")), german.to_string());
    assert_eq!(baked.reference_for(Some("fr")), french.to_string());
}

#[test]
fn a_duplicate_language_names_its_field() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("line.acaciadata");
    let text = format!(
        "{DOCUMENT}\n[[variants]]\nlanguage = \"de\"\nreference = \"project://assets/x.wav\"\n"
    );
    fs::write(&source, &text).unwrap();
    let parsed = AcaciaDataSource::parse(source.to_str().unwrap(), &text).unwrap();
    let Err(error) = DocumentImporter::<AudioLanguageVariants>::new().references(parsed) else {
        panic!("a duplicate language must be rejected");
    };
    assert!(
        error.to_string().contains("duplicate language 'de'"),
        "{error}"
    );
}
