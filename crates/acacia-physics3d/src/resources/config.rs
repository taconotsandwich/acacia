#[cfg(any(feature = "authoring", test))]
use acacia_app::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema,
    SettingsSection,
};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, FixedTimestep, Resource};
use glam::Vec3;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(default, deny_unknown_fields)]
pub struct PhysicsConfig3D {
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

impl Default for PhysicsConfig3D {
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

impl PhysicsConfig3D {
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
        if !self.max_velocity.is_finite() || self.max_velocity <= 0.0 {
            return Err(SettingsError::InvalidValue {
                field: "max_velocity".to_string(),
                message: "must be finite and greater than zero".to_string(),
            });
        }
        for (field, threshold) in [
            ("linear_sleep_threshold", self.linear_sleep_threshold),
            ("angular_sleep_threshold", self.angular_sleep_threshold),
            ("sleep_time_threshold", self.sleep_time_threshold),
        ] {
            if !threshold.is_finite() || threshold < 0.0 {
                return Err(SettingsError::InvalidValue {
                    field: field.to_string(),
                    message: "must be finite and non-negative".to_string(),
                });
            }
        }
        Ok(())
    }

    /// Resolve the delta for a scheduler-driven fixed update.
    ///
    /// The ECS clock owns simulation time whenever it is installed. Schedules
    /// without that clock use the validated project physics timestep.
    pub(crate) fn fixed_update_delta(&self, clock: Option<&FixedTimestep>) -> f32 {
        self.validate()
            .unwrap_or_else(|error| panic!("invalid PhysicsConfig3D: {error}"));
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

impl Resource for PhysicsConfig3D {}

impl SettingsProvider for PhysicsConfig3D {
    const KEY: &'static str = "physics";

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
impl AuthoringSettingsProvider for PhysicsConfig3D {
    const DISPLAY_NAME: &'static str = "Physics";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        self.validate()?;
        let mut table = Table::new();

        table.insert(
            "gravity".to_string(),
            Value::Array(vec![
                Value::Float(self.gravity.x as f64),
                Value::Float(self.gravity.y as f64),
                Value::Float(self.gravity.z as f64),
            ]),
        );
        table.insert(
            "fixed_timestep".to_string(),
            Value::Float(self.fixed_timestep as f64),
        );
        table.insert(
            "velocity_iterations".to_string(),
            Value::Integer(self.velocity_iterations as i64),
        );
        table.insert(
            "position_iterations".to_string(),
            Value::Integer(self.position_iterations as i64),
        );
        table.insert(
            "max_velocity".to_string(),
            Value::Float(self.max_velocity as f64),
        );
        table.insert(
            "linear_sleep_threshold".to_string(),
            Value::Float(self.linear_sleep_threshold as f64),
        );
        table.insert(
            "angular_sleep_threshold".to_string(),
            Value::Float(self.angular_sleep_threshold as f64),
        );
        table.insert(
            "sleep_time_threshold".to_string(),
            Value::Float(self.sleep_time_threshold as f64),
        );
        table.insert("ccd_enabled".to_string(), Value::Boolean(self.ccd_enabled));
        table.insert(
            "queries_hit_triggers".to_string(),
            Value::Boolean(self.queries_hit_triggers),
        );

        Ok(table)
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
#[path = "../tests/resources/config/mod.rs"]
mod tests;
