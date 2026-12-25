//! Assets the tests make, cataloged so that a graph's references to them
//! resolve.

use acacia_core::{Asset, AssetId, AssetState};
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, Handle, TomlCatalog};

/// Catalogs `id` as an asset of `T`. Its extension picks between the loaders of
/// one asset type.
pub(super) fn catalog<T: Asset>(server: &mut AssetServer, id: AssetId, extension: &str) {
    let type_name = T::TYPE_NAME;
    let catalog = format!(
        "schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{id}\"\ntype_name = \"{type_name}\"\n\
         content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://assets/{id}.{extension}\"]\n"
    );
    server.add_catalog(TomlCatalog::from_toml(&catalog).expect("the catalog reads"));
}

/// Catalogs `id` and loads `bytes` as its content.
pub(super) fn load<T: Asset>(server: &mut AssetServer, id: AssetId, extension: &str, bytes: &[u8]) -> Handle<T> {
    catalog::<T>(server, id, extension);
    let handle = server.load_from_bytes::<T>(id, bytes);
    server.process_dependencies();
    assert_eq!(handle.state(), AssetState::Loaded, "the fixture asset loads");
    handle
}
