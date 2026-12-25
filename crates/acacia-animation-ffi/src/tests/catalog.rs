use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_loader::{AssetServer, TomlCatalog};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_ffi::ffi::asset::acacia_asset_type_compatible_ref;

#[test]
fn shared_animation_catalog_keys_are_registered() {
    crate::register();
    assert_requestable::<acacia_animation_core::BoneMask>();
    assert_requestable::<acacia_animation_core::ParameterLayout>();
}

fn assert_requestable<T: Asset>() {
    let id = AssetId::new();
    let name = T::TYPE_NAME;
    let catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n\
         [[groups]]\n\
         id = 1\n\
         file = \"group.bin\"\n\
         compression = \"none\"\n\
         [[entries]]\n\
         asset_id = \"{id}\"\n\
         type_name = \"{name}\"\n\
         content_group = 1\n\
         offset = 0\n\
         compressed_size = 0\n\
         uncompressed_size = 0\n\
         keys = [\"project://assets/{id}.test\"]\n"
    );
    let mut server = AssetServer::new();
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    let mut world = World::new();
    world.insert_resource(server);
    enter_world(&mut world, |_| {
        let bytes = *id.value().as_bytes();
        // SAFETY: `name` points to `name.len()` readable UTF-8 bytes for the call.
        let compatible = unsafe { acacia_asset_type_compatible_ref(Some(&bytes), name.as_ptr(), name.len() as i32) };
        assert_eq!(compatible, 1, "{name} must be registered as requestable");
    })
    .expect("no world is bound");
}
