use acacia_asset::Importer;

mod packages;

pub(super) trait BuiltinImporterRegistry {
    fn register_builtin(&mut self, importer: impl Importer);
}

pub(super) fn register_enabled_importers(
    registry: &mut impl BuiltinImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    registry.register_builtin(crate::copy_importer::CopyImporter);
    packages::register_enabled_importers(registry, &package_enabled);
    registry.register_builtin(crate::node_importer::NodeImporter);
    #[cfg(feature = "import-worker-fixtures")]
    crate::worker::test_importers::register_enabled_importers(registry, &package_enabled);
}
