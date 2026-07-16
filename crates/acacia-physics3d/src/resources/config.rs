use acacia_app::{
    SettingsError, SettingsFieldDef, SettingsFieldType, SettingsProvider, SettingsRange,
    SettingsSchema, SettingsSection,
};
use acacia_ecs::{FixedTimestep, Resource, DEFAULT_FIXED_DELTA_SECS};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Physics3DConfig {
    pub gravity: Vec3,
    pub fixed_timestep: f32,
    pub velocity_iterations: u32,
    pub position_iterations: u32,
    /// Maximum linear velocity cap for rigid bodies.
    ///
    /// Reserved for future use. Rapier does not expose a per-simulation max
    /// velocity limit; this field is currently unused by the physics systems.
    pub max_velocity: f32,
    /// Linear velocity threshold below which a body is considered eligible for
    /// sleep. Applied per-body via `RigidBodyActivation` when inserting bodies.
    pub linear_sleep_threshold: f32,
    /// Angular velocity threshold (radians/second) below which a body is
    /// considered eligible for sleep. Applied per-body via
    /// `RigidBodyActivation` when inserting bodies.
    pub angular_sleep_threshold: f32,
    /// Duration (seconds) a body must remain below sleep velocity thresholds
    /// before it is put to sleep. Default: 2.0.
    pub sleep_time_threshold: f32,
    /// Global CCD toggle. When false, per-body CCD flags are ignored.
    /// Default: true.
    pub ccd_enabled: bool,
    /// Whether physics queries include trigger colliders when the query asks
    /// for the global trigger policy.
    pub queries_hit_triggers: bool,
}

impl Default for Physics3DConfig {
    fn default() -> Self {
        Self {
            gravity: Vec3::new(0.0, -9.81, 0.0),
            fixed_timestep: DEFAULT_FIXED_DELTA_SECS,
            velocity_iterations: 4,
            position_iterations: 1,
            max_velocity: 100.0,
            linear_sleep_threshold: 0.01,
            angular_sleep_threshold: 0.01,
            sleep_time_threshold: 2.0,
            ccd_enabled: true,
            queries_hit_triggers: true,
        }
    }
}

impl Physics3DConfig {
    /// Return a copy with all fields clamped to safe ranges.
    ///
    /// - `fixed_timestep`: clamped to `[1e-5, 0.1]`
    /// - `velocity_iterations` / `position_iterations`: clamped to `[1, 64]`
    /// - `linear_sleep_threshold` / `angular_sleep_threshold`: clamped to `[0.0, ..]`
    pub fn validated(&self) -> Self {
        Self {
            gravity: self.gravity,
            fixed_timestep: self.fixed_timestep.clamp(1e-5, 0.1),
            velocity_iterations: self.velocity_iterations.clamp(1, 64),
            position_iterations: self.position_iterations.clamp(1, 64),
            max_velocity: self.max_velocity,
            linear_sleep_threshold: self.linear_sleep_threshold.max(0.0),
            angular_sleep_threshold: self.angular_sleep_threshold.max(0.0),
            sleep_time_threshold: self.sleep_time_threshold.max(0.0),
            ccd_enabled: self.ccd_enabled,
            queries_hit_triggers: self.queries_hit_triggers,
        }
    }

    /// Resolve the delta for a scheduler-driven fixed update.
    ///
    /// The ECS clock owns simulation time whenever it is installed. The
    /// authored physics value remains a fallback for standalone schedules
    /// that run `FixedUpdate` without a [`FixedTimestep`] resource. Explicit
    /// manual simulation APIs supply their own delta and do not use this.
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

impl Resource for Physics3DConfig {}

impl SettingsProvider for Physics3DConfig {
    const KEY: &'static str = "physics";
    const DISPLAY_NAME: &'static str = "Physics";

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
            let z = arr
                .get(2)
                .and_then(|v| v.as_float())
                .unwrap_or(defaults.gravity.z as f64) as f32;
            Vec3::new(x, y, z)
        } else {
            defaults.gravity
        };

        let fixed_timestep = table
            .get("fixed_timestep")
            .and_then(|v| v.as_float())
            .map(|v| v as f32)
            .unwrap_or(defaults.fixed_timestep);

        let velocity_iterations = table
            .get("velocity_iterations")
            .and_then(|v| v.as_integer())
            .map(|v| v as u32)
            .unwrap_or(defaults.velocity_iterations);

        let position_iterations = table
            .get("position_iterations")
            .and_then(|v| v.as_integer())
            .map(|v| v as u32)
            .unwrap_or(defaults.position_iterations);

        let max_velocity = table
            .get("max_velocity")
            .and_then(|v| v.as_float())
            .map(|v| v as f32)
            .unwrap_or(defaults.max_velocity);

        let linear_sleep_threshold = table
            .get("linear_sleep_threshold")
            .and_then(|v| v.as_float())
            .map(|v| v as f32)
            .unwrap_or(defaults.linear_sleep_threshold);

        let angular_sleep_threshold = table
            .get("angular_sleep_threshold")
            .and_then(|v| v.as_float())
            .map(|v| v as f32)
            .unwrap_or(defaults.angular_sleep_threshold);

        let sleep_time_threshold = table
            .get("sleep_time_threshold")
            .and_then(|v| v.as_float())
            .map(|v| v as f32)
            .unwrap_or(defaults.sleep_time_threshold);

        let ccd_enabled = table
            .get("ccd_enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(defaults.ccd_enabled);

        let queries_hit_triggers = table
            .get("queries_hit_triggers")
            .and_then(|v| v.as_bool())
            .unwrap_or(defaults.queries_hit_triggers);

        Ok(Self {
            gravity,
            fixed_timestep,
            velocity_iterations,
            position_iterations,
            max_velocity,
            linear_sleep_threshold,
            angular_sleep_threshold,
            sleep_time_threshold,
            ccd_enabled,
            queries_hit_triggers,
        })
    }

    fn to_toml_table(&self) -> Result<toml::Table, SettingsError> {
        let mut table = toml::Table::new();

        table.insert(
            "gravity".to_string(),
            toml::Value::Array(vec![
                toml::Value::Float(self.gravity.x as f64),
                toml::Value::Float(self.gravity.y as f64),
                toml::Value::Float(self.gravity.z as f64),
            ]),
        );
        table.insert(
            "fixed_timestep".to_string(),
            toml::Value::Float(self.fixed_timestep as f64),
        );
        table.insert(
            "velocity_iterations".to_string(),
            toml::Value::Integer(self.velocity_iterations as i64),
        );
        table.insert(
            "position_iterations".to_string(),
            toml::Value::Integer(self.position_iterations as i64),
        );
        table.insert(
            "max_velocity".to_string(),
            toml::Value::Float(self.max_velocity as f64),
        );
        table.insert(
            "linear_sleep_threshold".to_string(),
            toml::Value::Float(self.linear_sleep_threshold as f64),
        );
        table.insert(
            "angular_sleep_threshold".to_string(),
            toml::Value::Float(self.angular_sleep_threshold as f64),
        );
        table.insert(
            "sleep_time_threshold".to_string(),
            toml::Value::Float(self.sleep_time_threshold as f64),
        );
        table.insert(
            "ccd_enabled".to_string(),
            toml::Value::Boolean(self.ccd_enabled),
        );
        table.insert(
            "queries_hit_triggers".to_string(),
            toml::Value::Boolean(self.queries_hit_triggers),
        );

        Ok(table)
    }

    fn validated(&self) -> Self {
        Physics3DConfig::validated(self)
    }

    fn schema() -> SettingsSchema {
        SettingsSchema {
            sections: vec![
                SettingsSection {
                    title: "Simulation".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "gravity".to_string(),
                            label: "Gravity".to_string(),
                            field_type: SettingsFieldType::Vec3,
                            tooltip: Some("World gravity vector (m/s\u{00B2})".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "fixed_timestep".to_string(),
                            label: "Fixed Timestep".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: Some("Physics update interval in seconds".to_string()),
                            range: Some(SettingsRange {
                                min: 0.001,
                                max: 0.1,
                            }),
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "velocity_iterations".to_string(),
                            label: "Velocity Iterations".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some("Solver velocity iterations per step".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "position_iterations".to_string(),
                            label: "Position Iterations".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some("Solver position stabilization iterations".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "ccd_enabled".to_string(),
                            label: "CCD Enabled".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some(
                                "Global continuous collision detection toggle".to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "queries_hit_triggers".to_string(),
                            label: "Queries Hit Triggers".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some(
                                "Whether physics queries include trigger colliders by default"
                                    .to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                    ],
                },
                SettingsSection {
                    title: "Sleep".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "linear_sleep_threshold".to_string(),
                            label: "Linear Threshold".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: Some(
                                "Linear velocity below which bodies can sleep".to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "angular_sleep_threshold".to_string(),
                            label: "Angular Threshold".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: Some(
                                "Angular velocity below which bodies can sleep".to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "sleep_time_threshold".to_string(),
                            label: "Time Threshold".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: Some(
                                "Duration (seconds) below velocity threshold before sleeping"
                                    .to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                    ],
                },
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults() {
        let config = Physics3DConfig::default();
        assert_eq!(config.gravity, Vec3::new(0.0, -9.81, 0.0));
        assert_eq!(config.fixed_timestep, DEFAULT_FIXED_DELTA_SECS);
        assert_eq!(config.velocity_iterations, 4);
        assert_eq!(config.position_iterations, 1);
        assert!((config.linear_sleep_threshold - 0.01).abs() < f32::EPSILON);
        assert!((config.angular_sleep_threshold - 0.01).abs() < f32::EPSILON);
        assert!((config.sleep_time_threshold - 2.0).abs() < f32::EPSILON);
        assert!(config.ccd_enabled);
        assert!(config.queries_hit_triggers);
    }

    #[test]
    fn invalid_timestep_clamped() {
        let config = Physics3DConfig {
            fixed_timestep: 0.0,
            velocity_iterations: 0,
            position_iterations: 100,
            linear_sleep_threshold: -1.0,
            angular_sleep_threshold: -0.5,
            ..Physics3DConfig::default()
        };
        let v = config.validated();
        assert!(
            v.fixed_timestep >= 1e-5,
            "timestep should be clamped to >= 1e-5, got {}",
            v.fixed_timestep
        );
        assert!(
            v.fixed_timestep <= 0.1,
            "timestep should be clamped to <= 0.1, got {}",
            v.fixed_timestep
        );
        assert!(
            v.velocity_iterations >= 1 && v.velocity_iterations <= 64,
            "velocity_iterations should be clamped to [1, 64], got {}",
            v.velocity_iterations
        );
        assert!(
            v.position_iterations >= 1 && v.position_iterations <= 64,
            "position_iterations should be clamped to [1, 64], got {}",
            v.position_iterations
        );
        assert!(
            v.linear_sleep_threshold >= 0.0,
            "linear_sleep_threshold should be non-negative, got {}",
            v.linear_sleep_threshold
        );
        assert!(
            v.angular_sleep_threshold >= 0.0,
            "angular_sleep_threshold should be non-negative, got {}",
            v.angular_sleep_threshold
        );
    }

    #[test]
    fn valid_config_passes_through_unchanged() {
        let config = Physics3DConfig::default();
        let v = config.validated();
        assert_eq!(config, v, "default config should pass validation unchanged");
    }

    #[test]
    fn config_serde_round_trip() {
        let config = Physics3DConfig {
            gravity: Vec3::new(0.0, -20.0, 0.0),
            fixed_timestep: 1.0 / 120.0,
            velocity_iterations: 8,
            position_iterations: 2,
            max_velocity: 200.0,
            linear_sleep_threshold: 0.2,
            angular_sleep_threshold: 0.2,
            sleep_time_threshold: 3.0,
            ccd_enabled: false,
            queries_hit_triggers: false,
        };
        let json = serde_json::to_string(&config).unwrap();
        let deserialized: Physics3DConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(config, deserialized);
    }
}
