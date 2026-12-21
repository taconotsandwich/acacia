use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use acacia_core::AssetState;
use acacia_core::{Asset, AssetId};
use acacia_loader::{AssetServer, Handle, TomlCatalog};
use serde::Serialize;

pub(crate) fn add_asset_catalog(server: &mut AssetServer, entries: &[(&str, AssetId, &str)]) {
    let mut catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n"
    );
    for (index, (key, id, type_name)) in entries.iter().enumerate() {
        catalog.push_str(&format!(
            "[[entries]]\nasset_id = \"{id}\"\ntype_name = \"{type_name}\"\n\
             content_group = 1\noffset = {index}\ncompressed_size = 0\n\
             uncompressed_size = 0\nkeys = [\"{key}\"]\n"
        ));
    }
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
}

pub(crate) fn load<T: Asset + Serialize>(server: &mut AssetServer, id: AssetId, value: &T) -> Handle<T> {
    let key = format!("project://assets/{id}.acaciadata");
    if !server.has_catalog_entry(id) {
        add_asset_catalog(server, &[(&key, id, T::TYPE_NAME)]);
    }
    let handle = server.load_from_bytes::<T>(id, &crate::asset_codec::encode(value).unwrap());
    server.process_dependencies();
    assert_eq!(
        handle.state(),
        AssetState::Loaded,
        "{:?}",
        acacia_loader::engine::handle_error(&handle)
    );
    handle
}
