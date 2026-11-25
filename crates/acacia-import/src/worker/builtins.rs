use acacia_import_core::ImporterRegistry;
use acacia_import_core::copy_importer::{CopyImporter, CopyImporterExtensions};

mod packages;

pub(super) fn register_enabled_importers(
    registry: &mut impl ImporterRegistry,
    package_enabled: impl Fn(&str) -> bool,
) {
    let mut copy_extensions = CopyImporterExtensions::default();
    packages::register_copy_importer_extensions(&mut copy_extensions, &package_enabled);
    registry.register_builtin(CopyImporter::new(copy_extensions));
    packages::register_enabled_importers(registry, &package_enabled);
    let typed = registry.take_typed_data_importers();
    registry.register_builtin(crate::acaciadata_importer::AcaciaDataImporter::new(typed));
    registry.register_builtin(crate::node_importer::NodeImporter);
    #[cfg(feature = "import-worker-fixtures")]
    crate::worker::test_importers::register_enabled_importers(registry, &package_enabled);
}
