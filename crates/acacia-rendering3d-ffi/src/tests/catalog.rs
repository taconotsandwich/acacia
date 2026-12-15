use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_loader::{AssetServer, TomlCatalog};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_ffi::ffi::asset::acacia_asset_type_compatible_ref;

#[test]
fn every_request_id_is_the_id_its_rust_type_declares() {
    crate::register();
    assert_requestable::<acacia_mesh::Mesh>();
    assert_requestable::<acacia_material::DiffusionProfile>();
    assert_requestable::<acacia_light3d::LightmapData>();
    assert_material_requestable::<acacia_material::UnlitMaterial>();
    assert_material_requestable::<acacia_material::PbrMaterial>();
    assert_material_requestable::<acacia_material::StylizedMaterial>();
}

fn assert_requestable<T: Asset>() {
    let id = AssetId::new();
    let name = T::TYPE_NAME;
    let catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n[[entries]]\nasset_id = \"{id}\"\ntype_name = \"{name}\"\ncontent_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\nkeys = [\"project://assets/{id}.test\"]\n"
    );
    let mut server = AssetServer::new();
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    let mut world = World::new();
    world.insert_resource(server);
    enter_world(&mut world, |_| {
        let bytes = *id.value().as_bytes();
        // SAFETY: the name's bytes remain readable for the call.
        let compatible = unsafe { acacia_asset_type_compatible_ref(Some(&bytes), name.as_ptr(), name.len() as i32) };
        assert_eq!(compatible, 1, "{} must be known and satisfy a request for itself", name);
    })
    .expect("no world is bound");
}

fn assert_material_requestable<T: Asset>() {
    let id = AssetId::new();
    let name = T::TYPE_NAME;
    let catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n[[entries]]\nasset_id = \"{id}\"\ntype_name = \"{name}\"\ncontent_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\nkeys = [\"project://assets/{id}.test\"]\n"
    );
    let mut server = AssetServer::new();
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    let mut world = World::new();
    world.insert_resource(server);
    enter_world(&mut world, |_| {
        let bytes = *id.value().as_bytes();
        // SAFETY: the name's bytes remain readable for the call.
        let compatible = unsafe { acacia_asset_type_compatible_ref(Some(&bytes), b"Material".as_ptr(), 8) };
        assert_eq!(
            compatible, 1,
            "{name} must satisfy the managed Material request after package registration"
        );
    })
    .expect("no world is bound");
}
