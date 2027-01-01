#[cfg(any(feature = "authoring", test))]
use acacia_app::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema, SettingsSection,
};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_core::Vector3;
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, FixedTimestep, Resource};
use acacia_physics_core::config::{
    fixed_update_delta, load_config_from_table, prepare_config_apply, validate_base_config, validate_non_negative_f32,
    validate_positive_f32,
};
#[cfg(any(feature = "authoring", test))]
use acacia_physics_core::gravity_to_value_array;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(default, deny_unknown_fields)]
pub struct PhysicsSettings3D {
    pub gravity: Vector3,
    pub fixed_timestep: f32,
    pub velocity_iterations: u32,
    pub position_iterations: u32,
    /// Maximum linear velocity cap for rigid bodies.
    pub max_velocity: f32,
    /// Linear velocity threshold below which a body is eligible for sleep.
    pub linear_sleep_threshold: f32,
    /// Angular velocity threshold (rad/s) below which a body is eligible for sleep.
    pub angular_sleep_threshold: f32,
    /// Duration (seconds) below velocity thresholds before sleeping.
    pub sleep_time_threshold: f32,
    /// Global continuous collision detection toggle.
    pub ccd_enabled: bool,
    /// Whether queries hit trigger colliders when asking for global policy.
    pub queries_hit_triggers: bool,
}

impl Default for PhysicsSettings3D {
    fn default() -> Self {
        Self {
            gravity: Vector3::new(0.0, -9.81, 0.0),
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

impl PhysicsSettings3D {
    pub fn validate(&self) -> Result<(), SettingsError> {
        validate_base_config(
            self.gravity.is_finite(),
            self.fixed_timestep,
            self.velocity_iterations,
            self.position_iterations,
        )?;
        validate_positive_f32("max_velocity", self.max_velocity)?;
        for (field, threshold) in [
            ("linear_sleep_threshold", self.linear_sleep_threshold),
            ("angular_sleep_threshold", self.angular_sleep_threshold),
            ("sleep_time_threshold", self.sleep_time_threshold),
        ] {
            validate_non_negative_f32(field, threshold)?;
        }
        Ok(())
    }

    pub(crate) fn fixed_update_delta(&self, clock: Option<&FixedTimestep>) -> f32 {
        fixed_update_delta("PhysicsSettings3D", self.validate(), self.fixed_timestep, clock)
    }
}

impl Resource for PhysicsSettings3D {}

impl SettingsProvider for PhysicsSettings3D {
    const KEY: &'static str = "physics3d";
    const TYPE_NAME: Option<&'static str> = Some("acacia.physics3d.physicssettings3d");

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        load_config_from_table(table, Self::validate)
    }

    fn prepare_apply(self, _world: &acacia_ecs::World) -> Result<PreparedSettingsApply, SettingsError> {
        prepare_config_apply(self, Self::validate)
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for PhysicsSettings3D {
    const DISPLAY_NAME: &'static str = "Physics 3D";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        self.validate()?;
        let mut table = Table::new();
        table.insert(
            "gravity".to_string(),
            gravity_to_value_array(&[self.gravity.x, self.gravity.y, self.gravity.z]),
        );
        table.insert("fixed_timestep".to_string(), Value::Float(self.fixed_timestep as f64));
        table.insert(
            "velocity_iterations".to_string(),
            Value::Integer(self.velocity_iterations as i64),
        );
        table.insert(
            "position_iterations".to_string(),
            Value::Integer(self.position_iterations as i64),
        );
        table.insert("max_velocity".to_string(), Value::Float(self.max_velocity as f64));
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
                            range: Some(SettingsRange { min: 0.001, max: 0.1 }),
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
                            tooltip: Some("Global continuous collision detection toggle".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "queries_hit_triggers".to_string(),
                            label: "Queries Hit Triggers".to_string(),
                            field_type: SettingsFieldType::Bool,
                            tooltip: Some("Whether physics queries include trigger colliders by default".to_string()),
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
                            tooltip: Some("Linear velocity below which bodies can sleep".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "angular_sleep_threshold".to_string(),
                            label: "Angular Threshold".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: Some("Angular velocity below which bodies can sleep".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "sleep_time_threshold".to_string(),
                            label: "Time Threshold".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: Some("Duration (seconds) below velocity threshold before sleeping".to_string()),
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
#[path = "../tests/resources/settings/mod.rs"]
mod tests;
