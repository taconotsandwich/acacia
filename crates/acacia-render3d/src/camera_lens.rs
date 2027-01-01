//! The lens a 3D camera carries: how it frames the scene (field of view
//! and clip planes) and its physical optics. The projection reads the
//! framing, Physical exposure the aperture and depth of field the rest.

use acacia_api_desc as desc;
use acacia_binary::Table;
use acacia_node::node_component::{field_error, group_key};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeError};

use crate::camera3d::Camera3DError;

/// A camera lens, in the units a cinematographer uses. Angles are in radians.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct CameraLens {
    /// Vertical field of view in radians, in (0, PI). A perspective
    /// projection reads it; an orthographic one frames by its size instead.
    pub field_of_view: f32,
    /// Distance to the near clip plane, in metres; positive and less than
    /// the far clip plane.
    pub near_clip: f32,
    /// Distance to the far clip plane, in metres.
    pub far_clip: f32,
    /// Sensor height in millimetres. With the vertical field of view it sets
    /// the focal length; 24 mm is a full-frame sensor.
    pub sensor_height: f32,
    /// Aperture as an f-number.
    pub aperture: f32,
    /// Distance to the plane in focus, in metres.
    pub focus_distance: f32,
    /// Number of aperture blades, at least 3. Depth of field spreads
    /// out-of-focus highlights into a polygon of as many sides.
    pub blade_count: u32,
    /// Rotation of the aperture blades, in radians anticlockwise. At 0 one
    /// corner of an out-of-focus highlight points straight up.
    pub blade_rotation: f32,
    /// How far the aperture blades bend outwards, from 0 for straight sides to
    /// 1 for a circle.
    pub blade_curvature: f32,
}

const DEFAULT_FIELD_OF_VIEW: f32 = std::f32::consts::FRAC_PI_3;
const DEFAULT_NEAR_CLIP: f32 = 0.1;
const DEFAULT_FAR_CLIP: f32 = 1000.0;
const DEFAULT_SENSOR_HEIGHT: f32 = 24.0;
const DEFAULT_APERTURE: f32 = 2.8;
const DEFAULT_FOCUS_DISTANCE: f32 = 10.0;
const DEFAULT_BLADE_COUNT: u32 = 5;

/// The fewest blades that close a polygon.
const MIN_BLADE_COUNT: u32 = 3;

/// The smallest authored field of view, in degrees, a node file keeps; a
/// smaller one loads as the default.
const MIN_AUTHORED_FIELD_OF_VIEW_DEGREES: f32 = 1e-3;

impl Default for CameraLens {
    fn default() -> Self {
        Self {
            field_of_view: DEFAULT_FIELD_OF_VIEW,
            near_clip: DEFAULT_NEAR_CLIP,
            far_clip: DEFAULT_FAR_CLIP,
            sensor_height: DEFAULT_SENSOR_HEIGHT,
            aperture: DEFAULT_APERTURE,
            focus_distance: DEFAULT_FOCUS_DISTANCE,
            blade_count: DEFAULT_BLADE_COUNT,
            blade_rotation: 0.0,
            blade_curvature: 0.0,
        }
    }
}

impl CameraLens {
    /// This lens with another [`field_of_view`](Self::field_of_view).
    #[must_use]
    pub const fn with_field_of_view(mut self, field_of_view: f32) -> Self {
        self.field_of_view = field_of_view;
        self
    }

    /// This lens with another [`near_clip`](Self::near_clip).
    #[must_use]
    pub const fn with_near_clip(mut self, near_clip: f32) -> Self {
        self.near_clip = near_clip;
        self
    }

    /// This lens with another [`far_clip`](Self::far_clip).
    #[must_use]
    pub const fn with_far_clip(mut self, far_clip: f32) -> Self {
        self.far_clip = far_clip;
        self
    }

    /// This lens with another [`sensor_height`](Self::sensor_height).
    #[must_use]
    pub const fn with_sensor_height(mut self, sensor_height: f32) -> Self {
        self.sensor_height = sensor_height;
        self
    }

    /// This lens with another [`aperture`](Self::aperture).
    #[must_use]
    pub const fn with_aperture(mut self, aperture: f32) -> Self {
        self.aperture = aperture;
        self
    }

    /// This lens with another [`focus_distance`](Self::focus_distance).
    #[must_use]
    pub const fn with_focus_distance(mut self, focus_distance: f32) -> Self {
        self.focus_distance = focus_distance;
        self
    }

    /// This lens with another [`blade_count`](Self::blade_count).
    #[must_use]
    pub const fn with_blade_count(mut self, blade_count: u32) -> Self {
        self.blade_count = blade_count;
        self
    }

    /// This lens with another [`blade_rotation`](Self::blade_rotation).
    #[must_use]
    pub const fn with_blade_rotation(mut self, blade_rotation: f32) -> Self {
        self.blade_rotation = blade_rotation;
        self
    }

    /// This lens with another [`blade_curvature`](Self::blade_curvature).
    #[must_use]
    pub const fn with_blade_curvature(mut self, blade_curvature: f32) -> Self {
        self.blade_curvature = blade_curvature;
        self
    }

    /// The lens, when a camera can carry it: a field of view in (0, PI), a far
    /// clip plane beyond a positive near one, a positive sensor height,
    /// aperture and focus distance, at least 3 blades, a finite blade rotation
    /// and a blade curvature in 0..=1.
    pub(crate) fn checked(self) -> Result<Self, Camera3DError> {
        let positive = |value: f32| value.is_finite() && value > 0.0;
        if !positive(self.field_of_view) || self.field_of_view >= std::f32::consts::PI {
            return Err(Camera3DError::FieldOfViewOutOfRange);
        }
        if !positive(self.near_clip) || !self.far_clip.is_finite() || self.far_clip <= self.near_clip {
            return Err(Camera3DError::ClipPlanesOutOfRange);
        }
        if !positive(self.sensor_height) {
            return Err(Camera3DError::SensorHeightOutOfRange);
        }
        if !positive(self.aperture) {
            return Err(Camera3DError::ApertureOutOfRange);
        }
        if !positive(self.focus_distance) {
            return Err(Camera3DError::FocusDistanceOutOfRange);
        }
        if self.blade_count < MIN_BLADE_COUNT {
            return Err(Camera3DError::BladeCountOutOfRange);
        }
        if !self.blade_rotation.is_finite() {
            return Err(Camera3DError::BladeRotationOutOfRange);
        }
        if !(0.0..=1.0).contains(&self.blade_curvature) {
            return Err(Camera3DError::BladeCurvatureOutOfRange);
        }
        Ok(self)
    }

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

/// The field of view and the blade rotation author in degrees, as the
/// inspector shows them, and load in radians, so they are lossy on the wire;
/// the other keys carry the field's value as it is. A lens no camera can carry
/// does not load.
impl DescriptorFieldGroup for CameraLens {
    type Value = Self;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![
            desc::field_descriptor!(
                format!("{field}FieldOfView"),
                format!("{_display} Field Of View"),
                desc::FieldType::F32,
            ),
            desc::field_descriptor!(
                format!("{field}NearClip"),
                format!("{_display} Near Clip"),
                desc::FieldType::F32,
            ),
            desc::field_descriptor!(
                format!("{field}FarClip"),
                format!("{_display} Far Clip"),
                desc::FieldType::F32,
            ),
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
            desc::field_descriptor!(
                format!("{field}BladeCurvature"),
                format!("{_display} Blade Curvature"),
                desc::FieldType::F32,
            ),
        ]
    }

    fn encode_group(value: &Self, field: &str, table: &mut Table) {
        table.insert(
            format!("{field}FieldOfView"),
            value.field_of_view.to_degrees().encode_field(),
        );
        table.insert(format!("{field}NearClip"), value.near_clip.encode_field());
        table.insert(format!("{field}FarClip"), value.far_clip.encode_field());
        table.insert(format!("{field}SensorHeight"), value.sensor_height.encode_field());
        table.insert(format!("{field}Aperture"), value.aperture.encode_field());
        table.insert(format!("{field}FocusDistance"), value.focus_distance.encode_field());
        table.insert(format!("{field}BladeCount"), value.blade_count.encode_field());
        table.insert(
            format!("{field}BladeRotation"),
            value.blade_rotation.to_degrees().encode_field(),
        );
        table.insert(format!("{field}BladeCurvature"), value.blade_curvature.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self, NodeError> {
        // A missing key reads as zero, so it loads the default as well.
        let field_of_view_degrees: f32 = group_key(component, &format!("{field}FieldOfView"), table, 0.0)?;
        let field_of_view = if field_of_view_degrees > MIN_AUTHORED_FIELD_OF_VIEW_DEGREES {
            field_of_view_degrees.to_radians()
        } else {
            DEFAULT_FIELD_OF_VIEW
        };
        let blade_rotation_degrees: f32 = group_key(component, &format!("{field}BladeRotation"), table, 0.0)?;
        Self {
            field_of_view,
            near_clip: group_key(component, &format!("{field}NearClip"), table, DEFAULT_NEAR_CLIP)?,
            far_clip: group_key(component, &format!("{field}FarClip"), table, DEFAULT_FAR_CLIP)?,
            sensor_height: group_key(component, &format!("{field}SensorHeight"), table, DEFAULT_SENSOR_HEIGHT)?,
            aperture: group_key(component, &format!("{field}Aperture"), table, DEFAULT_APERTURE)?,
            focus_distance: group_key(
                component,
                &format!("{field}FocusDistance"),
                table,
                DEFAULT_FOCUS_DISTANCE,
            )?,
            blade_count: group_key(component, &format!("{field}BladeCount"), table, DEFAULT_BLADE_COUNT)?,
            blade_rotation: blade_rotation_degrees.to_radians(),
            blade_curvature: group_key(component, &format!("{field}BladeCurvature"), table, 0.0)?,
        }
        .checked()
        .map_err(|error| field_error(component, field, error.to_string()))
    }
}
