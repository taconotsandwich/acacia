//! `AppPhysicsExt2D` — extension trait on `acacia_app::App` providing
//! `physics_2d_simulate(dt)`. Used in netcode lockstep / rollback when
//! `PhysicsConfig2D.simulation_mode == Script`.
//!
//! `AppQueriesExt2D` — extension trait for read-only physics queries
//! (raycast / shapecast / overlap / point-inside) addressed by `WorldId2D`.

use acacia_core::Entity;
use glam::Vec2;
use hashbrown::HashMap;

use crate::components::WorldId2D;
use crate::queries::{PhysicsHit2D, PhysicsOverlap2D, PhysicsQueryFilter2D, QueryShape2D};
use crate::resources::{ForceBuffer2D, ForceEntry2D, PhysicsConfig2D, PhysicsWorlds2D, SimulationMode2D};
use crate::systems;

pub trait AppPhysicsExt2D {
    /// Step every 2D physics world by `dt`. Runs cleanup → sync → step (at
    /// dt) → writeback. Use in netcode lockstep / rollback where
    /// `PhysicsConfig2D.simulation_mode == Script`.
    ///
    /// If called while `simulation_mode == FixedUpdate`, logs a warning and
    /// does nothing — calling alongside the scheduler-driven step would
    /// double-step every world.
    fn physics_2d_simulate(&mut self, dt: f32);
}

impl AppPhysicsExt2D for acacia_app::App {
    fn physics_2d_simulate(&mut self, dt: f32) {
        let mode = self.world.resource::<PhysicsConfig2D>().simulation_mode;
        if mode != SimulationMode2D::Script {
            tracing::warn!(
                "App::physics_2d_simulate called with simulation_mode != Script; \
                 ignoring to avoid double-stepping with the engine driver"
            );
            return;
        }

        systems::cleanup::cleanup_2d_exclusive(&mut self.world);
        systems::sync::sync_2d_exclusive(&mut self.world);

        let routing: HashMap<Entity, WorldId2D> = systems::sync::collect_world_ids(&self.world);
        let entries: Vec<ForceEntry2D> = self.world.resource_mut::<ForceBuffer2D>().drain();
        {
            let worlds = self.world.resource_mut::<PhysicsWorlds2D>();
            for entry in entries {
                if let Some(wid) = routing.get(&entry.entity())
                    && let Some(w) = worlds.get_mut(*wid)
                {
                    w.apply_force_entry(&entry);
                }
            }
            worlds.step_all(dt);
        }

        systems::writeback::writeback_2d_exclusive(&mut self.world);
        systems::publish::publish_2d_exclusive(&mut self.world);
    }
}

#[allow(clippy::too_many_arguments)]
pub trait AppQueriesExt2D {
    fn physics_2d_raycast(
        &self,
        world: WorldId2D,
        origin: Vec2,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D>;

    fn physics_2d_raycast_all(
        &self,
        world: WorldId2D,
        origin: Vec2,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsHit2D>;

    fn physics_2d_shape_cast(
        &self,
        world: WorldId2D,
        shape: QueryShape2D,
        origin: Vec2,
        angle: f32,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D>;

    fn physics_2d_overlap_circle(
        &self,
        world: WorldId2D,
        center: Vec2,
        radius: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D>;

    fn physics_2d_overlap_box(
        &self,
        world: WorldId2D,
        center: Vec2,
        half_extents: Vec2,
        angle: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D>;

    fn physics_2d_point_inside(
        &self,
        world: WorldId2D,
        point: Vec2,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D>;
}

impl AppQueriesExt2D for acacia_app::App {
    fn physics_2d_raycast(
        &self,
        world: WorldId2D,
        origin: Vec2,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        let worlds = self.world.resource::<PhysicsWorlds2D>();
        let w = worlds.get(world)?;
        w.raycast(origin, dir, max_distance, query)
    }

    fn physics_2d_raycast_all(
        &self,
        world: WorldId2D,
        origin: Vec2,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsHit2D> {
        let worlds = self.world.resource::<PhysicsWorlds2D>();
        match worlds.get(world) {
            Some(w) => w.raycast_all(origin, dir, max_distance, query),
            None => Vec::new(),
        }
    }

    fn physics_2d_shape_cast(
        &self,
        world: WorldId2D,
        shape: QueryShape2D,
        origin: Vec2,
        angle: f32,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        let worlds = self.world.resource::<PhysicsWorlds2D>();
        let w = worlds.get(world)?;
        w.shape_cast(shape, origin, angle, dir, max_distance, query)
    }

    fn physics_2d_overlap_circle(
        &self,
        world: WorldId2D,
        center: Vec2,
        radius: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D> {
        let worlds = self.world.resource::<PhysicsWorlds2D>();
        match worlds.get(world) {
            Some(w) => w.overlap_circle(center, radius, query),
            None => Vec::new(),
        }
    }

    fn physics_2d_overlap_box(
        &self,
        world: WorldId2D,
        center: Vec2,
        half_extents: Vec2,
        angle: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D> {
        let worlds = self.world.resource::<PhysicsWorlds2D>();
        match worlds.get(world) {
            Some(w) => w.overlap_box(center, half_extents, angle, query),
            None => Vec::new(),
        }
    }

    fn physics_2d_point_inside(
        &self,
        world: WorldId2D,
        point: Vec2,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D> {
        let worlds = self.world.resource::<PhysicsWorlds2D>();
        match worlds.get(world) {
            Some(w) => w.point_inside(point, query),
            None => Vec::new(),
        }
    }
}
