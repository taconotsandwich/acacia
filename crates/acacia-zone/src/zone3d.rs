use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_ecs::{Component, GlobalTransform3D, World};
use acacia_loader::Handle;
use acacia_node::node_component::{field_error, group_key};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};
use glam::Vec3;

use crate::profile::ZoneProfile;
use crate::zone::{self, Common, Zone};

/// The region a 3D zone covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZoneShape3D {
    /// Everywhere: the distance to the zone is always zero.
    #[default]
    Global,
    /// An oriented box of `box_size`, centred on the entity.
    Box,
    /// A sphere of `sphere_radius`, centred on the entity.
    Sphere,
}

/// A region with a priority, a blend distance and a weight, whose profile
/// holds the overrides it applies. Only 3D evaluation sees it.
///
/// Box and sphere zones take their centre, rotation and scale from the
/// entity's [`GlobalTransform3D`]; a box or sphere zone without one does not
/// take part. A disabled `Zone3D`, or one on an inactive node, does not take
/// part either.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(key = "acacia.zone.Zone3D", category = Core, icon = acacia_node::EditorIcons::MAP_PIN, dimension = Requires3D)]
#[component(enableable)]
pub struct Zone3D {
    #[node_component(rename = "Shape")]
    pub shape: ZoneShape3D,
    /// Edge lengths of a box zone, before the entity's scale.
    #[node_component(rename = "BoxSize", group = BoxSizeKeys)]
    pub box_size: Vec3,
    /// Radius of a sphere zone, before the entity's largest scale axis.
    #[node_component(rename = "SphereRadius", default = 0.5)]
    pub sphere_radius: f32,
    /// Zones apply in ascending priority, so a higher priority wins.
    #[node_component(rename = "Priority")]
    pub priority: i32,
    /// Distance outside the shape over which the zone fades out. Zero is a
    /// hard edge.
    #[node_component(rename = "BlendDistance")]
    pub blend_distance: f32,
    /// Strength of the zone, from 0 (no effect) to 1.
    #[node_component(rename = "Weight", default = 1.0)]
    pub weight: f32,
    /// The zone layers this zone belongs to. An evaluation only sees zones
    /// on at least one of the layers it asks for.
    #[node_component(rename = "Layers", default = 1, attribute = "ZoneLayers")]
    pub layers: u32,
    #[node_component(rename = "Profile")]
    pub profile: Handle<ZoneProfile>,
}

impl Default for Zone3D {
    fn default() -> Self {
        Self {
            shape: ZoneShape3D::Global,
            box_size: Vec3::ONE,
            sphere_radius: 0.5,
            priority: 0,
            blend_distance: 0.0,
            weight: 1.0,
            layers: 1,
            profile: Handle::new(AssetId::NIL),
        }
    }
}

impl Zone3D {
    /// World-space distance from `point` to the zone's shape: zero inside,
    /// and always zero for a global zone. `None` when a box or sphere zone
    /// has no transform to place it.
    pub fn distance(&self, point: Vec3, transform: Option<&GlobalTransform3D>) -> Option<f32> {
        if self.shape == ZoneShape3D::Global {
            return Some(0.0);
        }
        let transform = transform?;
        let scale = transform.scale.abs();
        let offset = point - transform.position;
        let distance = match self.shape {
            ZoneShape3D::Global => 0.0,
            ZoneShape3D::Box => {
                let local = transform.rotation.inverse() * offset;
                let half = self.box_size.abs() * scale * 0.5;
                (local.abs() - half).max(Vec3::ZERO).length()
            }
            ZoneShape3D::Sphere => {
                let radius = self.sphere_radius.abs() * scale.max_element();
                (offset.length() - radius).max(0.0)
            }
        };
        Some(distance)
    }

    /// How strongly the zone applies at `distance` from its shape:
    /// `weight * (1 - saturate(distance / blend_distance))`, with the weight
    /// clamped to [0, 1]. A blend distance of zero is a hard edge.
    pub fn blend_factor(&self, distance: f32) -> f32 {
        zone::blend_factor(self.weight, self.blend_distance, distance)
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
        self.shape == ZoneShape3D::Global
    }

    fn distance(&self, point: Vec3, transform: Option<&GlobalTransform3D>) -> Option<f32> {
        Zone3D::distance(self, point, transform)
    }
}

/// Register `Zone3D`, the transform that places it, and its node descriptor
/// when the world has a node registry.
pub(crate) fn install(world: &mut World) {
    world.register_component::<Zone3D>("Zone3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    if let Some(registry) = world.get_resource_mut::<NodeComponentRegistry>() {
        register_zone3d_descriptor(registry);
    }
}

/// Register the [`Zone3D`] node descriptor with `registry`. Calling it again
/// replaces the entry with an equivalent one.
///
/// Decoding a zone starts its profile through the world's
/// [`AssetServer`](acacia_loader::AssetServer), so a zone read from a node
/// file gets a profile that loads.
pub fn register_zone3d_descriptor(registry: &mut NodeComponentRegistry) {
    zone::register_descriptor::<Zone3D>(registry);
}

impl DescriptorField for ZoneShape3D {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(vec![
            "Global".to_string(),
            "Box".to_string(),
            "Sphere".to_string(),
        ])
    }

    fn descriptor_default() -> Self {
        Self::Global
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Global => "Global",
                Self::Box => "Box",
                Self::Sphere => "Sphere",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(text) = value.as_str() else {
            return Err(field_error(component, field, "must be a string"));
        };
        match text {
            "Global" => Ok(Self::Global),
            "Box" => Ok(Self::Box),
            "Sphere" => Ok(Self::Sphere),
            other => Err(field_error(
                component,
                field,
                format!("has invalid value '{other}'"),
            )),
        }
    }
}

/// The `BoxSizeX`/`BoxSizeY`/`BoxSizeZ` authored scalars of a box zone.
pub(crate) struct BoxSizeKeys;

impl DescriptorFieldGroup for BoxSizeKeys {
    type Value = Vec3;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        ["X", "Y", "Z"]
            .into_iter()
            .map(|axis| {
                desc::field_descriptor!(
                    format!("{field}{axis}"),
                    format!("{_display} {axis}"),
                    desc::FieldType::F32,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(format!("{field}X"), value.x.encode_field());
        table.insert(format!("{field}Y"), value.y.encode_field());
        table.insert(format!("{field}Z"), value.z.encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok(Vec3::new(
            group_key(component, &format!("{field}X"), table, 1.0)?,
            group_key(component, &format!("{field}Y"), table, 1.0)?,
            group_key(component, &format!("{field}Z"), table, 1.0)?,
        ))
    }
}
