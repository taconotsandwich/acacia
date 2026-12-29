use acacia_core::AssetId;
use acacia_editor_test_support::world_view::at;
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_mesh::cube_mesh;
use acacia_render3d::components::MeshFilter;
use acacia_rendering_editor::viewport::ViewportRenderer;
use glam::Vec3;

#[test]
fn pick_2d_path_does_not_engage_for_3d_world() {
    crate::initialize_editor_registry();
    // A pure-3D world must keep the ray-cast path: no 2D components means
    // has_2d_editor_surface is false and the cube still picks.
    let mut r = ViewportRenderer::new(256, 256);
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, at(Vec3::ZERO));
    let handle = Handle::<Mesh>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, cube_mesh());
    r.app
        .world
        .add_component(entity, acacia_render3d::engine::mesh_filter_from_handle(handle));
    r.entity_to_node.insert(entity, "cube".to_string());

    assert!(!r.has_2d_editor_surface(), "3D world must not enter 2D mode");
    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("cube"));
}
