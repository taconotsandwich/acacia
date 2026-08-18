#[cfg(all(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
mod sprite;
#[cfg(feature = "acacia-rendering2d")]
mod sprite_sheet;
#[cfg(feature = "acacia-terrain3d")]
mod terrain;

#[cfg(feature = "import-worker-fixtures")]
fn fixture_import_service(
    project_root: &std::path::Path,
    target: acacia_asset::ImportTarget,
    engine_packages: &[&str],
) -> crate::ProjectImportService {
    let executable = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
        .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture worker");
    let packages = std::iter::once("acacia-core")
        .chain(engine_packages.iter().copied())
        .map(str::to_string)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let initialization = acacia_import_protocol::WorkerInitialization::new(
        "acacia-test-engine",
        target,
        packages,
        Vec::new(),
    )
    .expect("fixture worker initialization");
    crate::ProjectImportService::fixture(
        project_root,
        std::path::Path::new(&executable),
        &initialization,
        crate::WorkerPoolConfig::default(),
    )
    .expect("start fixture project import service")
}
