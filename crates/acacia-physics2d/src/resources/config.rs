//! `PhysicsConfig2D` settings resource. Registered via `register_settings` so
//! the engine settings pipeline can load/save it from `physics2d.acaciadata`.
//!
//! Note: there is no `ccd_enabled` field here. Spec section 11 line 836 places
//! the global CCD toggle in `[physics]` (shared between 2D and 3D); slice C
//! will read from the shared `PhysicsConfig.ccd_enabled` when wiring CCD.

#[cfg(any(feature = "authoring", test))]
use acacia_app::AuthoringSettingsProvider;
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, FixedTimestep, Resource};
use glam::Vec2;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

/// Engine-driven step vs caller-driven step. `Script` mode causes the
/// scheduler-registered `physics_step_2d` to no-op so the caller can advance
/// the simulation manually via `App::physics2d_simulate(dt)`.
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
pub struct PhysicsConfig2D {
    pub gravity: Vec2,
    pub fixed_timestep: f32,
    pub simulation_mode: SimulationMode2D,
    pub velocity_iterations: u32,
    pub position_iterations: u32,
}

impl Default for PhysicsConfig2D {
    fn default() -> Self {
        Self {
            gravity: Vec2::new(0.0, -9.81),
            fixed_timestep: DEFAULT_FIXED_DELTA_SECS,
            simulation_mode: SimulationMode2D::FixedUpdate,
            velocity_iterations: 4,
            position_iterations: 1,
        }
    }
}

impl PhysicsConfig2D {
    pub fn validate(&self) -> Result<(), SettingsError> {
        if !self.gravity.is_finite() {
            return Err(SettingsError::InvalidValue {
                field: "gravity".to_string(),
                message: "all components must be finite".to_string(),
            });
        }
        if !self.fixed_timestep.is_finite() || !(1e-5..=0.1).contains(&self.fixed_timestep) {
            return Err(SettingsError::InvalidValue {
                field: "fixed_timestep".to_string(),
                message: "must be finite and between 0.00001 and 0.1".to_string(),
            });
        }
        for (field, iterations) in [
            ("velocity_iterations", self.velocity_iterations),
            ("position_iterations", self.position_iterations),
        ] {
            if !(1..=64).contains(&iterations) {
                return Err(SettingsError::InvalidValue {
                    field: field.to_string(),
                    message: "must be between 1 and 64".to_string(),
                });
            }
        }
        Ok(())
    }

    /// Resolve the delta for scheduler-driven 2D physics.
    ///
    /// When present, the ECS fixed clock is authoritative. Schedules without
    /// that clock use the validated project physics timestep.
    pub(crate) fn fixed_update_delta(&self, clock: Option<&FixedTimestep>) -> f32 {
        self.validate()
            .unwrap_or_else(|error| panic!("invalid PhysicsConfig2D: {error}"));
        let delta = clock
            .map(|clock| clock.fixed_delta_secs)
            .unwrap_or(self.fixed_timestep);
        assert!(
            delta.is_finite() && (1e-5..=0.1).contains(&delta),
            "FixedTimestep.fixed_delta_secs must be finite and between 0.00001 and 0.1, found {delta}"
        );
        delta
    }
}

impl Resource for PhysicsConfig2D {}

impl SettingsProvider for PhysicsConfig2D {
    const KEY: &'static str = "physics2d";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let config: Self = acacia_binary::from_value(acacia_binary::Value::Table(table.clone()))?;
        config.validate()?;
        Ok(config)
    }

    fn prepare_apply(
        self,
        _world: &acacia_ecs::World,
    ) -> Result<PreparedSettingsApply, SettingsError> {
        self.validate()?;
        Ok(Box::new(move |world| {
            world.insert_resource(self);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for PhysicsConfig2D {
    const DISPLAY_NAME: &'static str = "Physics 2D";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        self.validate()?;
        let mut table = Table::new();
        table.insert(
            "gravity".into(),
            Value::Array(vec![
                Value::Float(self.gravity.x as f64),
                Value::Float(self.gravity.y as f64),
            ]),
        );
        table.insert(
            "fixed_timestep".into(),
            Value::Float(self.fixed_timestep as f64),
        );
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
#[path = "../tests/resources/config/mod.rs"]
mod tests;
