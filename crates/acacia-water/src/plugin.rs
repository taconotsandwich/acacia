use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;

use crate::node_descriptor::{register_buoyancy_descriptor, register_water_surface_descriptor};
use crate::surfaces::{update_water_surfaces, WATER_SURFACES_SET};
use crate::{Buoyancy, WaterSurface, WaterSurfaces};

/// Registers the water surface and the buoyancy of the bodies in it with
/// the world and, when the app loads nodes, their authoring descriptors,
/// and keeps the world's [`WaterSurfaces`] moving on the fixed clock.
///
/// With the `physics-3d` feature the water also pushes the bodies that
/// carry a [`Buoyancy`], between the 3D physics sync and step. With the
/// `runtime-render` feature it draws its oceans and lakes into every 3D
/// view.
pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_component::<WaterSurface>("WaterSurface");
        app.world.register_component::<Buoyancy>("Buoyancy");
        app.world.insert_resource(WaterSurfaces::default());
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_water_surface_descriptor(registry);
            register_buoyancy_descriptor(registry);
        }
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            WATER_SURFACES_SET,
            update_water_surfaces,
        );
        #[cfg(feature = "physics-3d")]
        float_bodies_in_order(app);
        #[cfg(feature = "runtime-render")]
        {
            app.world
                .insert_resource(crate::gpu::WaterGpuFields::default());
            app.add_exclusive_system_to_set(
                Phase::PreRender,
                "WaterGpu",
                crate::gpu::update_gpu_water,
            );
            app.schedule
                .configure_set_order(Phase::PreRender, "CollectDrawLists", "WaterGpu");
        }
    }
}

#[cfg(feature = "physics-3d")]
fn float_bodies_in_order(app: &mut App) {
    use crate::float::{float_bodies, BUOYANCY_SET, PHYSICS_STEP_SET, PHYSICS_SYNC_SET};

    app.schedule
        .add_system_to_set(Phase::FixedUpdate, BUOYANCY_SET, float_bodies);
    app.schedule
        .configure_set_order(Phase::FixedUpdate, WATER_SURFACES_SET, BUOYANCY_SET);
    app.schedule
        .configure_set_order(Phase::FixedUpdate, PHYSICS_SYNC_SET, BUOYANCY_SET);
    app.schedule
        .configure_set_order(Phase::FixedUpdate, BUOYANCY_SET, PHYSICS_STEP_SET);
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
