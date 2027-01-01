//! `PhysicsSettings2D` settings resource.

#[cfg(any(feature = "authoring", test))]
use acacia_app::AuthoringSettingsProvider;
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_core::Vector2;
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, FixedTimestep, Resource};
use acacia_physics_core::config::{
    fixed_update_delta, load_config_from_table, prepare_config_apply, validate_base_config,
};
#[cfg(any(feature = "authoring", test))]
use acacia_physics_core::gravity_to_value_array;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use crate::components::WorldId2D;
use crate::resources::PhysicsWorlds2D;

/// Engine-driven step vs caller-driven step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(rename_all = "snake_case")]
pub enum SimulationMode2D {
    #[default]
    FixedUpdate,
    Script,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(default, deny_unknown_fields)]
pub struct PhysicsSettings2D {
    pub gravity: Vector2,
    pub fixed_timestep: f32,
    pub simulation_mode: SimulationMode2D,
    pub velocity_iterations: u32,
    pub position_iterations: u32,
}

impl Default for PhysicsSettings2D {
    fn default() -> Self {
        Self {
            gravity: Vector2::new(0.0, -9.81),
            fixed_timestep: DEFAULT_FIXED_DELTA_SECS,
            simulation_mode: SimulationMode2D::FixedUpdate,
            velocity_iterations: 4,
            position_iterations: 1,
        }
    }
}

impl PhysicsSettings2D {
    pub fn validate(&self) -> Result<(), SettingsError> {
        validate_base_config(
            self.gravity.is_finite(),
            self.fixed_timestep,
            self.velocity_iterations,
            self.position_iterations,
        )
    }

    /// Resolve the delta for scheduler-driven 2D physics.
    pub(crate) fn fixed_update_delta(&self, clock: Option<&FixedTimestep>) -> f32 {
        fixed_update_delta("PhysicsSettings2D", self.validate(), self.fixed_timestep, clock)
    }
}

impl Resource for PhysicsSettings2D {}

impl SettingsProvider for PhysicsSettings2D {
    const KEY: &'static str = "physics2d";
    const TYPE_NAME: Option<&'static str> = Some("acacia.physics2d.physicssettings2d");

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        load_config_from_table(table, Self::validate)
    }

    fn prepare_apply(self, _world: &acacia_ecs::World) -> Result<PreparedSettingsApply, SettingsError> {
        let gravity = self.gravity;
        let apply = prepare_config_apply(self, Self::validate)?;
        Ok(Box::new(move |world| {
            apply(world);
            if let Some(mut worlds) = world.get_resource_mut::<PhysicsWorlds2D>() {
                worlds.default_gravity = gravity;
                if let Some(default_world) = worlds.get_mut(WorldId2D::default()) {
                    default_world.gravity = gravity;
                }
            }
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for PhysicsSettings2D {
    const DISPLAY_NAME: &'static str = "Physics 2D";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        self.validate()?;
        let mut table = Table::new();
        table.insert(
            "gravity".into(),
            gravity_to_value_array(&[self.gravity.x, self.gravity.y]),
        );
        table.insert("fixed_timestep".into(), Value::Float(self.fixed_timestep as f64));
        let mode = match self.simulation_mode {
            SimulationMode2D::FixedUpdate => "fixed_update",
            SimulationMode2D::Script => "script",
        };
        table.insert("simulation_mode".into(), Value::String(mode.to_string()));
        table.insert(
            "velocity_iterations".into(),
            Value::Integer(self.velocity_iterations as i64),
        );
        table.insert(
            "position_iterations".into(),
            Value::Integer(self.position_iterations as i64),
        );
        Ok(table)
    }
}

#[cfg(test)]
#[path = "../tests/resources/settings/mod.rs"]
mod tests;
