use acacia_import_core::ImporterRegistry;

mod packages;

pub(super) fn register_enabled_importers(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    registry.register_builtin(crate::copy_importer::CopyImporter);
    packages::register_enabled_importers(registry, &package_enabled);
    let typed = registry.take_typed_data_importers();
    registry.register_builtin(crate::acaciadata_importer::AcaciaDataImporter::new(typed));
    registry.register_builtin(crate::node_importer::NodeImporter);
    #[cfg(feature = "import-worker-fixtures")]
    crate::worker::test_importers::register_enabled_importers(registry, &package_enabled);
}
