use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_loader::{AssetServer, TomlCatalog};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_ffi::ffi::asset::acacia_asset_type_compatible_ref;

/// The request table copies ids that the Rust asset types declare, so every
/// entry is pinned to the const it copies.
#[test]
fn every_request_id_is_the_id_its_rust_type_declares() {
    crate::register();
    assert_requestable::<acacia_audio_core::clip::AudioClip>();
    assert_requestable::<acacia_audio_event_model::AudioEventDefinition>();
    assert_requestable::<acacia_audio_mixer::event::snapshot::SnapshotData>();
    assert_requestable::<acacia_audio_spatial::schema::AudioSurfaceMaterial>();
    assert_requestable::<acacia_audio_device::source_graph::SourceGraphDefinition>();
    assert_requestable::<acacia_audio_event_model::schema::AudioLanguageVariants>();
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
        let bytes = *id.uuid().as_bytes();
        // SAFETY: the name's bytes remain readable for the call.
        let compatible = unsafe { acacia_asset_type_compatible_ref(Some(&bytes), name.as_ptr(), name.len() as i32) };
        assert_eq!(compatible, 1, "{} must be known and satisfy a request for itself", name);
    })
    .expect("no world is bound");
}
