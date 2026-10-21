use acacia_ecs::Component;
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReflectionProbeMode {
    #[default]
    Baked,
    Realtime,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReflectionProbeUpdate {
    #[default]
    OnLoad,
    EveryFrame,
    OnDemand,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReflectionProbeInfluence {
    #[default]
    Box,
    Sphere,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[component(enableable)]
pub struct ReflectionProbe {
    pub mode: ReflectionProbeMode,
    pub update: ReflectionProbeUpdate,
    pub time_sliced: bool,
    pub influence: ReflectionProbeInfluence,
    /// Local-space offset of the influence volume from the capture position.
    pub center: Vec3,
    /// Full box dimensions in metres.
    pub size: Vec3,
    pub radius: f32,
    pub blend_distance: f32,
    pub box_projection: bool,
    pub importance: i32,
    pub culling_mask: u32,
}

impl Default for ReflectionProbe {
    fn default() -> Self {
        Self {
            mode: ReflectionProbeMode::Baked,
            update: ReflectionProbeUpdate::OnLoad,
            time_sliced: true,
            influence: ReflectionProbeInfluence::Box,
            center: Vec3::ZERO,
            size: Vec3::splat(10.0),
            radius: 5.0,
            blend_distance: 1.0,
            box_projection: true,
            importance: 0,
            culling_mask: u32::MAX,
        }
    }
}

pub(crate) fn register_descriptor(registry: &mut acacia_node::NodeComponentRegistry) {
    use acacia_api_desc as desc;
    let field = |name, _display, ty| desc::field_descriptor!(name, _display, ty);
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.render3d.ReflectionProbe").unwrap(),
        "ReflectionProbe",
        "Reflection Probe",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    )
    .with_icon(desc::EditorIcons::LIGHT_BULB);
    descriptor.fields = vec![
        field(
            "mode",
            "Mode",
            desc::enum_field_type!(vec!["Baked".into(), "Realtime".into()]),
        ),
        field(
            "update",
            "Update",
            desc::enum_field_type!(vec![
                "OnLoad".into(),
                "EveryFrame".into(),
                "OnDemand".into()
            ]),
        ),
        field("time_sliced", "Time Sliced", desc::FieldType::Bool),
        field(
            "influence",
            "Influence",
            desc::enum_field_type!(vec!["Box".into(), "Sphere".into()]),
        ),
        field("center", "Center (m)", desc::FieldType::Vec3),
        field("size", "Size (m)", desc::FieldType::Vec3),
        field("radius", "Radius (m)", desc::FieldType::F32),
        field("blend_distance", "Blend Distance (m)", desc::FieldType::F32),
        field("box_projection", "Box Projection", desc::FieldType::Bool),
        field("importance", "Importance", desc::FieldType::I32),
        field("culling_mask", "Culling Mask", desc::FieldType::U32),
    ];
    registry.register_with_default_component_descriptor::<ReflectionProbe>(
        "ReflectionProbe",
        descriptor,
    );
}
