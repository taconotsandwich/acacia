fn pipeline_with_importer(
    asset_dir: impl Into<PathBuf>,
    project_root: impl Into<PathBuf>,
    importer: impl Importer,
) -> ImportPipeline {
    let mut registry = crate::ImporterRegistry::new();
    registry
        .register(importer)
        .expect("test importer metadata must be valid");
    let mut pipeline = registry.into_pipeline(project_root);
    pipeline.asset_dir = asset_dir.into();
    pipeline
}

fn pipeline_with_importer_and_target(
    asset_dir: impl Into<PathBuf>,
    project_root: impl Into<PathBuf>,
    target: acacia_asset::ImportTarget,
    importer: impl Importer,
) -> ImportPipeline {
    let mut registry = crate::ImporterRegistry::new();
    registry
        .register(importer)
        .expect("test importer metadata must be valid");
    let mut pipeline = registry.into_pipeline_with_target(project_root, target);
    pipeline.asset_dir = asset_dir.into();
    pipeline
}

fn resolved_output_path(pipeline: &ImportPipeline, asset_id: AssetId) -> PathBuf {
    pipeline
        .output_path(asset_id)
        .expect("resolve project import output")
        .expect("project import output exists")
}
