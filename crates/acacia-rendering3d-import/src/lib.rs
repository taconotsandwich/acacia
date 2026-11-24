#![forbid(unsafe_code)]

mod lighting;
mod mesh_importer;

use acacia_import_core::ImporterRegistry;

pub fn register(registry: &mut impl ImporterRegistry) {
    for importer in lighting::lighting_data() {
        registry.register_typed_data(importer);
    }
    registry.register_builtin(mesh_importer::MeshImporter);
}
