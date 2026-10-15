use super::*;
use acacia_asset::{AssetKey, ImportActionIdentity, ImportAssetDependency, ImporterSettings};
use acacia_audio::{GraphPin, SourceGraphNodeKind};
use acacia_core::AssetId;

#[test]
fn source_graph_import_tracks_dependencies_and_rewrites_clip_references() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("take.audiosourcegraph");
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "project://assets/take.wav".into(),
                channels: 1,
                looping: false,
                autoplay: true,
            },
        )
        .output("audio", GraphPin::new(1, "audio"));
    fs::write(&source, toml::to_string(&graph).unwrap()).unwrap();
    let (asset, clip) = (AssetId::new(), AssetId::new());
    let source_key = AssetKey::project("assets/take.audiosourcegraph").unwrap();
    let request = ImportAnalyzeRequest::new(
        asset,
        source_key.clone(),
        source.to_str().unwrap(),
        dir.path().to_str().unwrap(),
        ImporterSettings::empty(),
        Default::default(),
        [
            (source_key, asset),
            (AssetKey::project("assets/take.wav").unwrap(), clip),
        ]
        .into_iter()
        .collect(),
    )
    .unwrap();
    let importer = AudioDefinitionImporter::SourceGraph;
    assert_eq!(
        importer.analyze(&request).unwrap().asset_dependencies(),
        &[clip]
    );
    let base = crate::test_support::execute_request(
        asset,
        source.to_str().unwrap(),
        dir.path().join("cache").to_str().unwrap(),
        ImporterSettings::empty(),
    );
    let identity = ImportActionIdentity::new(
        base.identity().primary().clone(),
        Vec::new(),
        vec![
            ImportAssetDependency::new(clip, None, vec!["project://assets/take.wav".into()])
                .unwrap(),
        ],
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
    let result = importer.execute(&request, &mut ()).unwrap();
    assert_eq!(
        result.outputs[0].type_name,
        SourceGraphDefinition::TYPE_NAME
    );
    assert_eq!(result.outputs[0].dependencies, vec![clip]);
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();
    let mut decoded = SourceGraphDefinition::from_runtime_bytes(&bytes).unwrap();
    assert_eq!(*decoded.asset_references_mut()[0], clip.to_string());
    *graph.asset_references_mut()[0] = clip.to_string();
    assert_eq!(decoded, graph);
    decoded.validate_structure().unwrap();
}
