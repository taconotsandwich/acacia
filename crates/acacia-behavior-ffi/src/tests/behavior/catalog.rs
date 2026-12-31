use acacia_behavior::BehaviorGraph;
use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, TomlCatalog};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_ffi::ffi::asset::acacia_asset_type_compatible_ref;

/// Managed scripts ask for a behavior graph by the id the compiled graph
/// declares, so registering the package makes that request known.
#[test]
fn a_behavior_graph_request_is_known_once_the_package_registers() {
    crate::register();
    let id = AssetId::new();
    let name = BehaviorGraph::TYPE_NAME;
    let catalog = format!(
        "schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{id}\"\ntype_name = \"{name}\"\ncontent_group = 1\noffset = 0\n\
         compressed_size = 0\nuncompressed_size = 0\nkeys = [\"project://assets/{id}.test\"]\n"
    );
    let mut server = AssetServer::new();
    server.add_catalog(TomlCatalog::from_toml(&catalog).expect("the fixture catalog parses"));
    let mut world = World::new();
    world.insert_resource(server);
    enter_world(&mut world, |_| {
        let bytes = *id.value().as_bytes();
        // SAFETY: the name's bytes remain readable for the call.
        let compatible = unsafe { acacia_asset_type_compatible_ref(Some(&bytes), name.as_ptr(), name.len() as i32) };
        assert_eq!(compatible, 1, "{name} must be known and satisfy a request for itself");
    })
    .expect("no world is bound");
}
