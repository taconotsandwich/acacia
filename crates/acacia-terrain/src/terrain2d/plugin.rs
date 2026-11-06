use acacia_app::{App, Plugin};
use acacia_ecs::{GlobalTransform2D, Phase};
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;

use super::{
    ShapeMeshCache, ShapeProfileLoader, Terrain2D, rebuild_terrain2d_mesh_system,
    register_terrain2d_descriptor,
};

pub struct TerrainPlugin2D;

impl Plugin for TerrainPlugin2D {
    fn build(&self, app: &mut App) {
        app.world.register_component::<Terrain2D>("Terrain2D");
        #[cfg(feature = "physics-2d")]
        {
            app.world
                .register_component::<acacia_physics2d::Collider2D>("Collider2D");
            app.world
                .register_component::<super::collider::ShapeColliderWarning>(
                    "ShapeColliderWarning",
                );
        }
        app.world
            .register_component::<ShapeMeshCache>("ShapeMeshCache");
        app.world
            .register_component::<GlobalTransform2D>("GlobalTransform2D");
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_terrain2d_descriptor(registry);
        }
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        {
            let server = app.world.resource_mut::<AssetServer>();
            acacia_render2d::register_texture_atlas_data_loaders(server);
            server.register_loader(acacia_render2d::SpriteLoader);
            server.register_loader(ShapeProfileLoader);
        }
        app.add_exclusive_system(Phase::PreRender, rebuild_terrain2d_mesh_system);
        #[cfg(feature = "physics-2d")]
        app.add_exclusive_system(Phase::PreRender, super::sync_terrain2d_collider_system);
    }
}
