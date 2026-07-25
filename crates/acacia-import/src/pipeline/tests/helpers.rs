fn pipeline_with_importer(
    asset_dir: impl Into<PathBuf>,
    project_root: impl Into<PathBuf>,
    importer: impl Importer,
) -> ImportPipeline {
    let asset_dir = asset_dir.into();
    let project_root = project_root.into();
    assert_eq!(
        asset_dir,
        project_root.join("assets"),
        "test pipeline must use the project asset root"
    );
    let mut registry = crate::ImporterRegistry::new("acacia-test-engine").unwrap();
    registry
        .register(
            importer,
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .expect("test importer metadata must be valid");
    registry.into_pipeline(project_root)
}

fn pipeline_with_importer_and_target(
    asset_dir: impl Into<PathBuf>,
    project_root: impl Into<PathBuf>,
    target: acacia_asset::ImportTarget,
    importer: impl Importer,
) -> ImportPipeline {
    let asset_dir = asset_dir.into();
    let project_root = project_root.into();
    assert_eq!(
        asset_dir,
        project_root.join("assets"),
        "test pipeline must use the project asset root"
    );
    let mut registry = crate::ImporterRegistry::new("acacia-test-engine").unwrap();
    registry
        .register(
            importer,
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .expect("test importer metadata must be valid");
    registry.into_pipeline_with_target(project_root, target)
}

fn resolved_output_path(pipeline: &ImportPipeline, asset_id: AssetId) -> PathBuf {
    pipeline
        .output_path(asset_id)
        .expect("resolve project import output")
        .expect("project import output exists")
}
