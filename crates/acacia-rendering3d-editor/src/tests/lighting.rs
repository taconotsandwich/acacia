use acacia_core::AssetId;
use acacia_ecs::WorldTransform3D;
use acacia_editor_test_support::world_view::test_world;
use acacia_light3d::LightingBakeProfile;
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use acacia_mesh::primitives::cube_mesh;
use acacia_node::NodeData;
use acacia_render3d::{GlobalIllumination, MeshFilter, MeshRenderer};
use acacia_rendering_editor::viewport::ViewportRenderer;
use uuid::Uuid;

use super::lighting_status;

fn loaded_cube() -> Handle<Mesh> {
    let handle = Handle::<Mesh>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, cube_mesh());
    handle
}

#[test]
fn lighting_status_reports_global_illumination_mode() {
    crate::initialize_editor_registry();
    let node_id = Uuid::new_v4();
    let mut renderer = ViewportRenderer::new_without_gpu(16, 16);
    renderer
        .set_world(&test_world(vec![NodeData::general(node_id, "Wall")]))
        .unwrap();
    let entity = renderer.app.world.lookup_by_id(node_id).unwrap();
    renderer.app.world.register_component::<MeshFilter>("MeshFilter");
    renderer.app.world.register_component::<MeshRenderer>("MeshRenderer");
    renderer
        .app
        .world
        .register_component::<WorldTransform3D>("WorldTransform3D");
    let mut filter = MeshFilter::default();
    acacia_render3d::engine::mesh_filter_set_handle(&mut filter, loaded_cube());
    renderer.app.world.add_component(entity, filter);
    renderer.app.world.add_component(entity, MeshRenderer::default());
    renderer.app.world.add_component(entity, WorldTransform3D::identity());

    let profile = LightingBakeProfile::default();
    let node_key = node_id.to_string();
    let probe_status = lighting_status(&renderer, &profile, &node_key);
    assert!(probe_status.starts_with("GI: Probe volumes;"), "{probe_status}");

    acacia_render3d::engine::set_mesh_renderer_global_illumination(
        &mut renderer.app.world.get_component_mut::<MeshRenderer>(entity).unwrap(),
        GlobalIllumination::Lightmap,
    );
    let lightmap_status = lighting_status(&renderer, &profile, &node_key);
    assert!(lightmap_status.starts_with("GI: Lightmap;"), "{lightmap_status}");
}
