fn pipeline_with_importer(
    asset_dir: impl Into<PathBuf>,
    cache_dir: impl Into<PathBuf>,
    importer: impl Importer,
) -> ImportPipeline {
    let mut registry = crate::ImporterRegistry::new();
    registry
        .register(importer)
        .expect("test importer metadata must be valid");
    registry.into_pipeline(asset_dir, cache_dir)
}

fn pipeline_with_importer_and_target(
    asset_dir: impl Into<PathBuf>,
    cache_dir: impl Into<PathBuf>,
    target: acacia_asset::ImportTarget,
    importer: impl Importer,
) -> ImportPipeline {
    let mut registry = crate::ImporterRegistry::new();
    registry
        .register(importer)
        .expect("test importer metadata must be valid");
    registry.into_pipeline_with_target(asset_dir, cache_dir, target)
}

fn empty_pipeline(
    asset_dir: impl Into<PathBuf>,
    cache_dir: impl Into<PathBuf>,
) -> ImportPipeline {
    crate::ImporterRegistry::new().into_pipeline(asset_dir, cache_dir)
}
