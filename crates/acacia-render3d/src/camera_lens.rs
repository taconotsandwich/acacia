//! The physical lens a 3D camera carries. Its aperture feeds Physical
//! exposure; the depth-of-field effect reads the rest.

use acacia_api_desc as desc;
use acacia_binary::Table;
use acacia_node::node_component::group_key;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeError};

/// A camera lens, in the units a cinematographer uses.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CameraLens {
    /// Sensor height in millimetres. With the vertical field of view it sets
    /// the focal length; 24 mm is a full-frame sensor.
    pub sensor_height: f32,
    /// Aperture as an f-number.
    pub aperture: f32,
    /// Distance to the plane in focus, in metres.
    pub focus_distance: f32,
    /// Number of aperture blades. Depth of field spreads out-of-focus
    /// highlights into a polygon of as many sides, or a disc for fewer than
    /// three.
    pub blade_count: u32,
    /// Rotation of the aperture blades, in degrees anticlockwise. At 0 one
    /// corner of an out-of-focus highlight points straight up.
    pub blade_rotation: f32,
}

const DEFAULT_SENSOR_HEIGHT: f32 = 24.0;
const DEFAULT_APERTURE: f32 = 2.8;
const DEFAULT_FOCUS_DISTANCE: f32 = 10.0;
const DEFAULT_BLADE_COUNT: u32 = 5;

impl Default for CameraLens {
    fn default() -> Self {
        Self {
            sensor_height: DEFAULT_SENSOR_HEIGHT,
            aperture: DEFAULT_APERTURE,
            focus_distance: DEFAULT_FOCUS_DISTANCE,
            blade_count: DEFAULT_BLADE_COUNT,
            blade_rotation: 0.0,
        }
    }
}

impl CameraLens {
    /// The focal length in millimetres that gives this sensor the vertical
    /// field of view `fov_y` (radians).
    pub fn focal_length_for_fov(&self, fov_y: f32) -> f32 {
        self.sensor_height / (2.0 * (fov_y * 0.5).tan())
    }

    /// The vertical field of view in radians that a focal length in
    /// millimetres gives this sensor.
    pub fn fov_for_focal_length(&self, focal_length: f32) -> f32 {
        2.0 * (self.sensor_height / (2.0 * focal_length)).atan()
    }
}

impl DescriptorFieldGroup for CameraLens {
    type Value = Self;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![
            desc::field_descriptor!(
                format!("{field}SensorHeight"),
                format!("{_display} Sensor Height"),
                desc::FieldType::F32,
            ),
            desc::field_descriptor!(
                format!("{field}Aperture"),
                format!("{_display} Aperture"),
                desc::FieldType::F32,
            ),
            desc::field_descriptor!(
                format!("{field}FocusDistance"),
                format!("{_display} Focus Distance"),
                desc::FieldType::F32,
            ),
            desc::field_descriptor!(
                format!("{field}BladeCount"),
                format!("{_display} Blade Count"),
                desc::FieldType::U32,
            ),
            desc::field_descriptor!(
                format!("{field}BladeRotation"),
                format!("{_display} Blade Rotation"),
                desc::FieldType::F32,
            ),
        ]
    }

    fn encode_group(value: &Self, field: &str, table: &mut Table) {
        table.insert(
            format!("{field}SensorHeight"),
            value.sensor_height.encode_field(),
        );
        table.insert(format!("{field}Aperture"), value.aperture.encode_field());
        table.insert(
            format!("{field}FocusDistance"),
            value.focus_distance.encode_field(),
        );
        table.insert(
            format!("{field}BladeCount"),
            value.blade_count.encode_field(),
        );
        table.insert(
            format!("{field}BladeRotation"),
            value.blade_rotation.encode_field(),
        );
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self, NodeError> {
        Ok(Self {
            sensor_height: group_key(
                component,
                &format!("{field}SensorHeight"),
                table,
                DEFAULT_SENSOR_HEIGHT,
            )?,
            aperture: group_key(
                component,
                &format!("{field}Aperture"),
                table,
                DEFAULT_APERTURE,
            )?,
            focus_distance: group_key(
                component,
                &format!("{field}FocusDistance"),
                table,
                DEFAULT_FOCUS_DISTANCE,
            )?,
            blade_count: group_key(
                component,
                &format!("{field}BladeCount"),
                table,
                DEFAULT_BLADE_COUNT,
            )?,
            blade_rotation: group_key(component, &format!("{field}BladeRotation"), table, 0.0)?,
        })
    }
}
