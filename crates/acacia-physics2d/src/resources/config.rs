//! `Physics2DConfig` settings resource. Registered via `register_settings` so
//! the engine settings pipeline can load/save it from `physics2d.acaciadata`.
//!
//! Note: there is no `ccd_enabled` field here. Spec section 11 line 836 places
//! the global CCD toggle in `[physics]` (shared between 2D and 3D); slice C
//! will read from the shared `PhysicsConfig.ccd_enabled` when wiring CCD.

use acacia_app::settings::SettingsError;
use acacia_app::SettingsProvider;
use acacia_ecs::{FixedTimestep, Resource, DEFAULT_FIXED_DELTA_SECS};
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// Engine-driven step vs caller-driven step. `Script` mode causes the
/// scheduler-registered `physics_step_2d` to no-op so the caller can advance
/// the simulation manually via `App::physics2d_simulate(dt)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimulationMode {
    #[default]
    FixedUpdate,
    Script,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Physics2DConfig {
    pub gravity: Vec2,
    pub fixed_timestep: f32,
    pub simulation_mode: SimulationMode,
    pub velocity_iterations: u32,
    pub position_iterations: u32,
}

impl Default for Physics2DConfig {
    fn default() -> Self {
        Self {
            gravity: Vec2::new(0.0, -9.81),
            fixed_timestep: DEFAULT_FIXED_DELTA_SECS,
            simulation_mode: SimulationMode::FixedUpdate,
            velocity_iterations: 4,
            position_iterations: 1,
        }
    }
}

impl Physics2DConfig {
    /// Clamped copy. Mirrors `PhysicsConfig::validated`.
    pub fn validated(&self) -> Self {
        Self {
            gravity: self.gravity,
            fixed_timestep: self.fixed_timestep.clamp(1e-5, 0.1),
            simulation_mode: self.simulation_mode,
            velocity_iterations: self.velocity_iterations.clamp(1, 64),
            position_iterations: self.position_iterations.clamp(1, 64),
        }
    }

    /// Resolve the delta for scheduler-driven 2D physics.
    ///
    /// When present, the ECS fixed clock is authoritative. The authored
    /// value is retained as a fallback for standalone schedules; Script mode
    /// continues to use the explicit `physics2d_simulate(dt)` argument.
    pub(crate) fn fixed_update_delta(&self, clock: Option<&FixedTimestep>) -> f32 {
        clock
            .map(|clock| clock.fixed_delta_secs)
            .filter(|delta| delta.is_finite() && *delta > 0.0)
            .unwrap_or_else(|| {
                let configured = self.fixed_timestep.clamp(1e-5, 0.1);
                if configured.is_finite() {
                    configured
                } else {
                    DEFAULT_FIXED_DELTA_SECS
                }
            })
    }
}

impl Resource for Physics2DConfig {}

impl SettingsProvider for Physics2DConfig {
    const KEY: &'static str = "physics2d";
    const DISPLAY_NAME: &'static str = "Physics 2D";

    fn from_toml_table(table: &toml::Table) -> Result<Self, SettingsError> {
        let defaults = Self::default();

        let gravity = if let Some(arr) = table.get("gravity").and_then(|v| v.as_array()) {
            let x = arr
                .first()
                .and_then(|v| v.as_float())
                .unwrap_or(defaults.gravity.x as f64) as f32;
            let y = arr
                .get(1)
                .and_then(|v| v.as_float())
                .unwrap_or(defaults.gravity.y as f64) as f32;
            Vec2::new(x, y)
        } else {
            defaults.gravity
        };

        let fixed_timestep = table
            .get("fixed_timestep")
            .and_then(|v| v.as_float())
            .map(|f| f as f32)
            .unwrap_or(defaults.fixed_timestep);

        let simulation_mode = match table.get("simulation_mode").and_then(|v| v.as_str()) {
            Some("script") => SimulationMode::Script,
            Some("fixed_update") | None => SimulationMode::FixedUpdate,
            Some(other) => {
                return Err(SettingsError::InvalidValue {
                    field: "simulation_mode".to_string(),
                    message: format!(
                        "unknown value '{other}' (expected 'fixed_update' or 'script')"
                    ),
                });
            }
        };

        let velocity_iterations = table
            .get("velocity_iterations")
            .and_then(|v| v.as_integer())
            .map(|i| i as u32)
            .unwrap_or(defaults.velocity_iterations);

        let position_iterations = table
            .get("position_iterations")
            .and_then(|v| v.as_integer())
            .map(|i| i as u32)
            .unwrap_or(defaults.position_iterations);

        Ok(Self {
            gravity,
            fixed_timestep,
            simulation_mode,
            velocity_iterations,
            position_iterations,
        })
    }

    fn to_toml_table(&self) -> Result<toml::Table, SettingsError> {
        let mut table = toml::Table::new();
        table.insert(
            "gravity".into(),
            toml::Value::Array(vec![
                toml::Value::Float(self.gravity.x as f64),
                toml::Value::Float(self.gravity.y as f64),
            ]),
        );
        table.insert(
            "fixed_timestep".into(),
            toml::Value::Float(self.fixed_timestep as f64),
        );
        let mode = match self.simulation_mode {
            SimulationMode::FixedUpdate => "fixed_update",
            SimulationMode::Script => "script",
        };
        table.insert(
            "simulation_mode".into(),
            toml::Value::String(mode.to_string()),
        );
        table.insert(
            "velocity_iterations".into(),
            toml::Value::Integer(self.velocity_iterations as i64),
        );
        table.insert(
            "position_iterations".into(),
            toml::Value::Integer(self.position_iterations as i64),
        );
        Ok(table)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults() {
        let c = Physics2DConfig::default();
        assert_eq!(c.gravity, Vec2::new(0.0, -9.81));
        assert_eq!(c.fixed_timestep, DEFAULT_FIXED_DELTA_SECS);
        assert_eq!(c.simulation_mode, SimulationMode::FixedUpdate);
    }

    #[test]
    fn validated_clamps_fixed_timestep() {
        let c = Physics2DConfig {
            fixed_timestep: 1e-10,
            ..Physics2DConfig::default()
        };
        assert!((c.validated().fixed_timestep - 1e-5).abs() < 1e-8);

        let c2 = Physics2DConfig {
            fixed_timestep: 10.0,
            ..Physics2DConfig::default()
        };
        assert!((c2.validated().fixed_timestep - 0.1).abs() < 1e-8);
    }

    #[test]
    fn toml_round_trip() {
        let c = Physics2DConfig {
            gravity: Vec2::new(1.0, -5.0),
            fixed_timestep: 1.0 / 120.0,
            simulation_mode: SimulationMode::Script,
            velocity_iterations: 8,
            position_iterations: 2,
        };
        let table = c.to_toml_table().unwrap();
        let back = Physics2DConfig::from_toml_table(&table).unwrap();
        assert_eq!(c, back);
    }

    #[test]
    fn toml_unknown_simulation_mode_errors() {
        let mut table = toml::Table::new();
        table.insert(
            "simulation_mode".into(),
            toml::Value::String("bogus".into()),
        );
        let r = Physics2DConfig::from_toml_table(&table);
        assert!(r.is_err());
    }
}
