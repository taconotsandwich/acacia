use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_ecs::{Component, GlobalTransform3D, World};
use acacia_loader::Handle;
use acacia_node::node_component::group_key;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};
use glam::Vec3;

use crate::ZoneError;
use crate::geometry3d::{ZoneGeometry3D, ZoneShape3D};
use crate::profile::ZoneProfile;
use crate::validation::check_zone_falloff;
use crate::zone::{Common, Zone, decode_coord_list, decode_coords, encode_coords, register_descriptor, shape_error};

/// A region that overrides engine settings near a 3D point.
///
/// Finite shapes are placed by the entity's [`GlobalTransform3D`]; a shaped
/// zone without one or with invalid geometry does not apply anywhere.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.zone.Zone3D",
    category = Core,
    icon = acacia_node::EditorIcons::MAP_PIN,
    dimension = Requires3D
)]
#[component(enableable)]
pub struct Zone3D {
    #[node_component(rename = "Shape", group = ZoneShape3D)]
    pub shape: ZoneShape3D,
    #[node_component(rename = "Priority")]
    pub priority: i32,
    #[node_component(rename = "BlendDistance")]
    pub blend_distance: f32,
    #[node_component(rename = "Weight", default = 1.0)]
    pub weight: f32,
    #[node_component(rename = "Layers", default = 1, attribute = "ZoneLayers")]
    pub layers: u32,
    #[node_component(rename = "Profile")]
    pub profile: Handle<ZoneProfile>,
}

impl Default for Zone3D {
    fn default() -> Self {
        Self {
            shape: ZoneShape3D::Global,
            priority: 0,
            blend_distance: 0.0,
            weight: 1.0,
            layers: 1,
            profile: Handle::new(AssetId::NIL),
        }
    }
}

impl Zone3D {
    /// Validate the authored fields and inline shape data on this component.
    pub fn validate(&self) -> Result<(), ZoneError> {
        self.shape.validate().map_err(|err| ZoneError {
            type_name: Some("Zone3D".into()),
            ..err
        })?;
        check_zone_falloff("Zone3D", self.blend_distance, self.weight)
    }
}

impl Zone for Zone3D {
    type Point = Vec3;
    type Transform = GlobalTransform3D;

    fn common(&self) -> Common<'_> {
        Common {
            priority: self.priority,
            blend_distance: self.blend_distance,
            weight: self.weight,
            layers: self.layers,
            profile: &self.profile,
        }
    }

    fn profile_mut(&mut self) -> &mut Handle<ZoneProfile> {
        &mut self.profile
    }

    fn is_global(&self) -> bool {
        matches!(self.shape, ZoneShape3D::Global)
    }

    fn prepared_distance(&self, point: Vec3, transform: Option<&GlobalTransform3D>) -> Option<f32> {
        if matches!(self.shape, ZoneShape3D::Global) {
            return Some(0.0);
        }
        let transform = transform?;
        ZoneGeometry3D::prepare(&self.shape, transform.position, transform.rotation, transform.scale)
            .ok()
            .map(|geometry| geometry.project(point).distance)
    }
}

pub(crate) fn install(world: &mut World) {
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Zone3D>("Zone3D");
    if let Some(registry) = world.get_resource_mut::<NodeComponentRegistry>() {
        register(registry);
    }
}

pub(crate) fn register(registry: &mut NodeComponentRegistry) {
    register_descriptor::<Zone3D>(registry);
}

impl DescriptorFieldGroup for ZoneShape3D {
    type Value = Self;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![
            desc::field_descriptor!(
                field,
                _display,
                desc::enum_field_type!(vec![
                    "Global".to_string(),
                    "Box".to_string(),
                    "Sphere".to_string(),
                    "Capsule".to_string(),
                    "Cylinder".to_string(),
                    "ConvexHull".to_string(),
                ]),
            ),
            desc::field_descriptor!("Size", "Size", desc::FieldType::Vec3),
            desc::field_descriptor!("Radius", "Radius", desc::FieldType::F32),
            desc::field_descriptor!("HalfHeight", "Half Height", desc::FieldType::F32),
            desc::field_descriptor!(
                "Points",
                "Points",
                desc::FieldType::Array {
                    element: Box::new(desc::FieldType::Vec3),
                },
            ),
        ]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        match value {
            Self::Global => {
                table.insert(field.to_string(), Value::String("Global".to_string()));
            }
            Self::Box { size } => {
                table.insert(field.to_string(), Value::String("Box".to_string()));
                table.insert("Size".to_string(), encode_coords(size.to_array()));
            }
            Self::Sphere { radius } => {
                table.insert(field.to_string(), Value::String("Sphere".to_string()));
                table.insert("Radius".to_string(), radius.encode_field());
            }
            Self::Capsule { radius, half_height } => {
                table.insert(field.to_string(), Value::String("Capsule".to_string()));
                table.insert("Radius".to_string(), radius.encode_field());
                table.insert("HalfHeight".to_string(), half_height.encode_field());
            }
            Self::Cylinder { radius, half_height } => {
                table.insert(field.to_string(), Value::String("Cylinder".to_string()));
                table.insert("Radius".to_string(), radius.encode_field());
                table.insert("HalfHeight".to_string(), half_height.encode_field());
            }
            Self::ConvexHull { points } => {
                table.insert(field.to_string(), Value::String("ConvexHull".to_string()));
                table.insert(
                    "Points".to_string(),
                    Value::Array(points.iter().map(|p| encode_coords(p.to_array())).collect()),
                );
            }
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let kind: String = group_key(component, field, table, "Global".to_string())?;
        match kind.as_str() {
            "Global" => Ok(Self::Global),
            "Box" => {
                let size = match table.get("Size") {
                    Some(value) => decode_coords::<3>(component, "Size", value)?,
                    None => [1.0, 1.0, 1.0],
                };
                Ok(Self::Box {
                    size: Vec3::from_array(size),
                })
            }
            "Sphere" => Ok(Self::Sphere {
                radius: group_key(component, "Radius", table, 0.5)?,
            }),
            "Capsule" => Ok(Self::Capsule {
                radius: group_key(component, "Radius", table, 0.5)?,
                half_height: group_key(component, "HalfHeight", table, 0.5)?,
            }),
            "Cylinder" => Ok(Self::Cylinder {
                radius: group_key(component, "Radius", table, 0.5)?,
                half_height: group_key(component, "HalfHeight", table, 0.5)?,
            }),
            "ConvexHull" => {
                let raw = decode_coord_list::<3>(component, "Points", table)?;
                Ok(Self::ConvexHull {
                    points: raw.into_iter().map(Vec3::from_array).collect(),
                })
            }
            other => Err(shape_error(component, field, format!("has invalid value '{other}'"))),
        }
    }
}
