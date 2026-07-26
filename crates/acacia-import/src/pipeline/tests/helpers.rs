fn fixture_worker_registry(
    target: acacia_asset::ImportTarget,
    fixture_packages: impl IntoIterator<Item = &'static str>,
) -> crate::registry::ImporterRegistry {
    fixture_worker_registry_with_config(
        target,
        fixture_packages,
        crate::worker::WorkerPoolConfig::default(),
    )
}

fn fixture_worker_registry_with_config(
    target: acacia_asset::ImportTarget,
    fixture_packages: impl IntoIterator<Item = &'static str>,
    config: crate::worker::WorkerPoolConfig,
) -> crate::registry::ImporterRegistry {
    let executable = PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the prebuilt fixture worker"),
    );
    assert!(
        executable.is_absolute(),
        "ACACIA_IMPORT_FIXTURE_WORKER_PATH must be absolute"
    );
    assert!(
        executable
            .metadata()
            .map(|metadata| metadata.is_file())
            .unwrap_or(false),
        "ACACIA_IMPORT_FIXTURE_WORKER_PATH must name an existing file"
    );

    let mut packages = std::collections::BTreeSet::from(["acacia-core".to_string()]);
    packages.extend(
        fixture_packages
            .into_iter()
            .map(std::string::ToString::to_string),
    );
    let initialization = acacia_import_protocol::WorkerInitialization::new(
        "acacia-test-engine",
        target,
        packages.into_iter().collect(),
        Vec::new(),
    )
    .expect("fixture worker initialization must be valid");
    crate::registry::ImporterRegistry::start_worker_with_config(
        &executable,
        &initialization,
        config,
    )
        .expect("fixture worker must start")
}

fn pipeline_with_packages(
    asset_dir: impl Into<PathBuf>,
    project_root: impl Into<PathBuf>,
    target: acacia_asset::ImportTarget,
    fixture_packages: impl IntoIterator<Item = &'static str>,
) -> ImportPipeline {
    let asset_dir = asset_dir.into();
    let project_root = project_root.into();
    assert_eq!(
        asset_dir,
        project_root.join("assets"),
        "test pipeline must use the project asset root"
    );
    ImportPipeline::with_importer_registry(
        project_root,
        fixture_worker_registry(target, fixture_packages),
        None,
    )
}

fn pipeline_with_packages_and_config(
    asset_dir: impl Into<PathBuf>,
    project_root: impl Into<PathBuf>,
    target: acacia_asset::ImportTarget,
    fixture_packages: impl IntoIterator<Item = &'static str>,
    config: crate::worker::WorkerPoolConfig,
) -> ImportPipeline {
    let asset_dir = asset_dir.into();
    let project_root = project_root.into();
    assert_eq!(
        asset_dir,
        project_root.join("assets"),
        "test pipeline must use the project asset root"
    );
    ImportPipeline::with_importer_registry(
        project_root,
        fixture_worker_registry_with_config(target, fixture_packages, config),
        None,
    )
}

fn pipeline_with_importer(
    asset_dir: impl Into<PathBuf>,
    project_root: impl Into<PathBuf>,
    fixture: impl WorkerFixture,
) -> ImportPipeline {
    pipeline_with_packages(
        asset_dir,
        project_root,
        acacia_asset::ImportTarget::default(),
        [fixture.package()],
    )
}

fn pipeline_with_importer_and_target(
    asset_dir: impl Into<PathBuf>,
    project_root: impl Into<PathBuf>,
    target: acacia_asset::ImportTarget,
    fixture: impl WorkerFixture,
) -> ImportPipeline {
    pipeline_with_packages(asset_dir, project_root, target, [fixture.package()])
}

fn resolved_output_path(pipeline: &ImportPipeline, asset_id: AssetId) -> PathBuf {
    pipeline
        .output_path(asset_id)
        .expect("resolve project import output")
        .expect("project import output exists")
}
