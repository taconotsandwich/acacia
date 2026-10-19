use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_ecs::{Component, GlobalTransform2D, World};
use acacia_loader::Handle;
use acacia_node::node_component::{field_error, group_key};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};
use glam::Vec2;

use crate::profile::ZoneProfile;
use crate::zone::{self, Common, Zone};

/// The region a 2D zone covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZoneShape2D {
    /// Everywhere: the distance to the zone is always zero.
    #[default]
    Global,
    /// An oriented rectangle of `rect_size`, centred on the entity.
    Rect,
    /// A circle of `circle_radius`, centred on the entity.
    Circle,
}

/// The 2D counterpart of `Zone3D`: a region with a priority, a blend distance
/// and a weight, whose profile holds the overrides it applies. It shares
/// zone profiles and zone layers with `Zone3D`; only 2D evaluation sees it.
///
/// Rect and circle zones take their centre, rotation and scale from the
/// entity's [`GlobalTransform2D`]; a rect or circle zone without one does not
/// take part. A disabled `Zone2D`, or one on an inactive node, does not take
/// part either.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(key = "acacia.zone.Zone2D", category = Core, icon = acacia_node::EditorIcons::MAP_PIN, dimension = Requires2D)]
#[component(enableable)]
pub struct Zone2D {
    #[node_component(rename = "Shape")]
    pub shape: ZoneShape2D,
    /// Edge lengths of a rect zone, before the entity's scale.
    #[node_component(rename = "RectSize", group = RectSizeKeys)]
    pub rect_size: Vec2,
    /// Radius of a circle zone, before the entity's larger scale axis.
    #[node_component(rename = "CircleRadius", default = 0.5)]
    pub circle_radius: f32,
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

impl Default for Zone2D {
    fn default() -> Self {
        Self {
            shape: ZoneShape2D::Global,
            rect_size: Vec2::ONE,
            circle_radius: 0.5,
            priority: 0,
            blend_distance: 0.0,
            weight: 1.0,
            layers: 1,
            profile: Handle::new(AssetId::NIL),
        }
    }
}

impl Zone2D {
    /// World-space distance from `point` to the zone's shape: zero inside,
    /// and always zero for a global zone. `None` when a rect or circle zone
    /// has no transform to place it.
    pub fn distance(&self, point: Vec2, transform: Option<&GlobalTransform2D>) -> Option<f32> {
        if self.shape == ZoneShape2D::Global {
            return Some(0.0);
        }
        let transform = transform?;
        let scale = transform.scale.abs();
        let offset = point - transform.position;
        let distance = match self.shape {
            ZoneShape2D::Global => 0.0,
            ZoneShape2D::Rect => {
                let local = Vec2::from_angle(-transform.rotation).rotate(offset);
                let half = self.rect_size.abs() * scale * 0.5;
                (local.abs() - half).max(Vec2::ZERO).length()
            }
            ZoneShape2D::Circle => {
                let radius = self.circle_radius.abs() * scale.max_element();
                (offset.length() - radius).max(0.0)
            }
        };
        Some(distance)
    }

    /// How strongly the zone applies at `distance` from its shape, by the
    /// same rule as `Zone3D`: `weight * (1 - saturate(distance /
    /// blend_distance))`, with the weight clamped to [0, 1]. A blend distance
    /// of zero is a hard edge.
    pub fn blend_factor(&self, distance: f32) -> f32 {
        zone::blend_factor(self.weight, self.blend_distance, distance)
    }
}

impl Zone for Zone2D {
    type Point = Vec2;
    type Transform = GlobalTransform2D;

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
        self.shape == ZoneShape2D::Global
    }

    fn distance(&self, point: Vec2, transform: Option<&GlobalTransform2D>) -> Option<f32> {
        Zone2D::distance(self, point, transform)
    }
}

/// Register `Zone2D`, the transform that places it, and its node descriptor
/// when the world has a node registry.
pub(crate) fn install(world: &mut World) {
    world.register_component::<Zone2D>("Zone2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    if let Some(registry) = world.get_resource_mut::<NodeComponentRegistry>() {
        register_zone2d_descriptor(registry);
    }
}

/// Register the [`Zone2D`] node descriptor with `registry`. Calling it again
/// replaces the entry with an equivalent one.
///
/// Decoding a zone starts its profile through the world's
/// [`AssetServer`](acacia_loader::AssetServer), so a zone read from a node
/// file gets a profile that loads.
pub fn register_zone2d_descriptor(registry: &mut NodeComponentRegistry) {
    zone::register_descriptor::<Zone2D>(registry);
}

impl DescriptorField for ZoneShape2D {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(vec![
            "Global".to_string(),
            "Rect".to_string(),
            "Circle".to_string(),
        ])
    }

    fn descriptor_default() -> Self {
        Self::Global
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Global => "Global",
                Self::Rect => "Rect",
                Self::Circle => "Circle",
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
            "Rect" => Ok(Self::Rect),
            "Circle" => Ok(Self::Circle),
            other => Err(field_error(
                component,
                field,
                format!("has invalid value '{other}'"),
            )),
        }
    }
}

/// The `RectSizeX`/`RectSizeY` authored scalars of a rect zone.
pub(crate) struct RectSizeKeys;

impl DescriptorFieldGroup for RectSizeKeys {
    type Value = Vec2;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        ["X", "Y"]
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
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok(Vec2::new(
            group_key(component, &format!("{field}X"), table, 1.0)?,
            group_key(component, &format!("{field}Y"), table, 1.0)?,
        ))
    }
}
