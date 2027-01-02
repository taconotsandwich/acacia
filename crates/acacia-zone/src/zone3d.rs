use crate::engine::ZoneProfileHandle;
use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::AssetRef;
use acacia_core::{AssetId, Vector3};
use acacia_curve::Curve;
use acacia_ecs::{Component, World, WorldTransform3D};
use acacia_loader::Handle;
use acacia_node::node_component::{OptionalCurveField, group_key};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};

use crate::ZoneError;
use crate::geometry3d::ZoneShape3D;
use crate::profile::ZoneProfile;
use crate::validation::check_zone_falloff;
use crate::zone::{Zone, decode_coord_list, decode_coords, encode_coords, register_descriptor, shape_error};

/// A region that overrides engine settings near a 3D point.
///
/// Finite shapes are placed by the entity's [`WorldTransform3D`]; a shaped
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
    pub(crate) shape: ZoneShape3D,
    #[node_component(rename = "Priority")]
    pub(crate) priority: i32,
    #[node_component(rename = "BlendDistance")]
    pub(crate) blend_distance: f32,
    #[node_component(rename = "Falloff", group = OptionalCurveField)]
    pub(crate) falloff: Option<Curve<f32>>,
    #[node_component(rename = "Weight", default = 1.0)]
    pub(crate) weight: f32,
    #[node_component(rename = "Layers", default = 1, attribute = "ZoneLayers")]
    pub(crate) layers: u32,
    #[node_component(rename = "Profile")]
    pub(crate) profile: Handle<ZoneProfile>,
}

impl Default for Zone3D {
    fn default() -> Self {
        Self {
            shape: ZoneShape3D::Global,
            priority: 0,
            blend_distance: 0.0,
            falloff: None,
            weight: 1.0,
            layers: 1,
            profile: Handle::new(AssetId::NIL),
        }
    }
}

impl Zone3D {
    pub fn shape(&self) -> &ZoneShape3D {
        &self.shape
    }

    pub fn set_shape(&mut self, shape: ZoneShape3D) {
        self.shape = shape;
    }

    pub fn with_shape(mut self, shape: ZoneShape3D) -> Self {
        self.shape = shape;
        self
    }

    pub fn priority(&self) -> i32 {
        self.priority
    }

    pub fn set_priority(&mut self, priority: i32) {
        self.priority = priority;
    }

    pub fn with_priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    pub fn blend_distance(&self) -> f32 {
        self.blend_distance
    }

    pub fn set_blend_distance(&mut self, blend_distance: f32) {
        self.blend_distance = blend_distance;
    }

    pub fn with_blend_distance(mut self, blend_distance: f32) -> Self {
        self.blend_distance = blend_distance;
        self
    }

    /// How the zone fades across its blend distance: a curve over `[0, 1]`,
    /// from the shape's edge at 0 to the blend distance at 1, giving the
    /// share of the weight that applies there, clamped to `[0, 1]`. `None`
    /// fades linearly from full weight to none.
    pub fn falloff(&self) -> Option<&Curve<f32>> {
        self.falloff.as_ref()
    }

    pub fn set_falloff(&mut self, falloff: Option<Curve<f32>>) {
        self.falloff = falloff;
    }

    pub fn with_falloff(mut self, falloff: Option<Curve<f32>>) -> Self {
        self.falloff = falloff;
        self
    }

    pub fn weight(&self) -> f32 {
        self.weight
    }

    pub fn set_weight(&mut self, weight: f32) {
        self.weight = weight;
    }

    pub fn with_weight(mut self, weight: f32) -> Self {
        self.weight = weight;
        self
    }

    pub fn layers(&self) -> u32 {
        self.layers
    }

    pub fn set_layers(&mut self, layers: u32) {
        self.layers = layers;
    }

    pub fn with_layers(mut self, layers: u32) -> Self {
        self.layers = layers;
        self
    }

    pub fn profile(&self) -> AssetRef<ZoneProfile> {
        AssetRef::new(self.profile.id())
    }

    pub fn set_profile(&mut self, profile: AssetRef<ZoneProfile>) {
        if self.profile.id() != profile.id() {
            self.set_profile_handle(Handle::new(profile.id()));
        }
    }

    pub fn with_profile(mut self, profile: AssetRef<ZoneProfile>) -> Self {
        self.set_profile(profile);
        self
    }

    /// Validate the authored fields and inline shape data on this component.
    pub fn validate(&self) -> Result<(), ZoneError> {
        self.shape.validate().map_err(|err| ZoneError {
            type_name: Some("Zone3D".into()),
            ..err
        })?;
        check_zone_falloff("Zone3D", self.blend_distance, self.weight, self.falloff.as_ref())
    }
}

impl Zone for Zone3D {
    fn profile_mut(&mut self) -> &mut Handle<ZoneProfile> {
        &mut self.profile
    }
}

pub(crate) fn install(world: &mut World) {
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Zone3D>("Zone3D");
    if let Some(mut registry) = world.get_resource_mut::<NodeComponentRegistry>() {
        register(&mut registry);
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
                    size: Vector3::from_array(size),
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
                    points: raw.into_iter().map(Vector3::from_array).collect(),
                })
            }
            other => Err(shape_error(component, field, format!("has invalid value '{other}'"))),
        }
    }
}
