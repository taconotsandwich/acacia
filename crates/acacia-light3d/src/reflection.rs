use acacia_app::RenderLayerMask;
use acacia_ecs::Component;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::engine;
use crate::error::Light3DError;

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
#[serde(default)]
#[component(enableable)]
pub struct ReflectionProbe {
    pub(crate) mode: ReflectionProbeMode,
    pub(crate) update: ReflectionProbeUpdate,
    pub(crate) time_sliced: bool,
    pub(crate) influence: ReflectionProbeInfluence,
    /// Local-space offset of the influence volume from the capture position.
    pub(crate) center: Vec3,
    /// Full box dimensions in metres.
    pub(crate) size: Vec3,
    pub(crate) radius: f32,
    pub(crate) blend_distance: f32,
    pub(crate) box_projection: bool,
    pub(crate) importance: i32,
    pub(crate) culling_mask: u32,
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

/// Coalesced runtime capture requests, consumed once by the reflection owner.
#[derive(Default)]
pub struct ReflectionProbeRequests(std::collections::HashSet<acacia_core::Entity>);
impl acacia_ecs::Resource for ReflectionProbeRequests {}

impl ReflectionProbeRequests {
    pub fn contains(&self, entity: acacia_core::Entity) -> bool {
        self.0.contains(&entity)
    }
}

impl ReflectionProbe {
    pub fn mode(&self) -> ReflectionProbeMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: ReflectionProbeMode) {
        self.mode = mode;
    }

    #[must_use]
    pub fn with_mode(mut self, mode: ReflectionProbeMode) -> Self {
        self.mode = mode;
        self
    }

    pub fn update(&self) -> ReflectionProbeUpdate {
        self.update
    }

    pub fn set_update(&mut self, update: ReflectionProbeUpdate) {
        self.update = update;
    }

    #[must_use]
    pub fn with_update(mut self, update: ReflectionProbeUpdate) -> Self {
        self.update = update;
        self
    }

    pub fn time_sliced(&self) -> bool {
        self.time_sliced
    }

    pub fn set_time_sliced(&mut self, time_sliced: bool) {
        self.time_sliced = time_sliced;
    }

    #[must_use]
    pub fn with_time_sliced(mut self, time_sliced: bool) -> Self {
        self.time_sliced = time_sliced;
        self
    }

    pub fn influence(&self) -> ReflectionProbeInfluence {
        self.influence
    }

    pub fn set_influence(&mut self, influence: ReflectionProbeInfluence) {
        self.influence = influence;
    }

    #[must_use]
    pub fn with_influence(mut self, influence: ReflectionProbeInfluence) -> Self {
        self.influence = influence;
        self
    }

    pub fn center(&self) -> Vec3 {
        self.center
    }

    /// Set the local-space center. Refuses a non-finite component.
    pub fn set_center(&mut self, center: Vec3) -> Result<(), Light3DError> {
        let center = engine::check_set_reflection_probe_center(self, center)?;
        engine::apply_set_reflection_probe_center(self, center);
        Ok(())
    }

    /// This probe with the given center.
    pub fn with_center(mut self, center: Vec3) -> Result<Self, Light3DError> {
        self.set_center(center)?;
        Ok(self)
    }

    pub fn size(&self) -> Vec3 {
        self.size
    }

    /// Set the size in metres. Refuses a side that is not a finite value
    /// above 0.
    pub fn set_size(&mut self, size: Vec3) -> Result<(), Light3DError> {
        let size = engine::check_set_reflection_probe_size(self, size)?;
        engine::apply_set_reflection_probe_size(self, size);
        Ok(())
    }

    /// This probe with the given size.
    pub fn with_size(mut self, size: Vec3) -> Result<Self, Light3DError> {
        self.set_size(size)?;
        Ok(self)
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// Set the radius in metres. Refuses anything but a finite value above 0.
    pub fn set_radius(&mut self, radius: f32) -> Result<(), Light3DError> {
        let radius = engine::check_set_reflection_probe_radius(self, radius)?;
        engine::apply_set_reflection_probe_radius(self, radius);
        Ok(())
    }

    /// This probe with the given radius.
    pub fn with_radius(mut self, radius: f32) -> Result<Self, Light3DError> {
        self.set_radius(radius)?;
        Ok(self)
    }

    pub fn blend_distance(&self) -> f32 {
        self.blend_distance
    }

    /// Set the blend distance in metres. Refuses a negative or
    /// non-finite value.
    pub fn set_blend_distance(&mut self, blend_distance: f32) -> Result<(), Light3DError> {
        let blend_distance = engine::check_set_reflection_probe_blend_distance(self, blend_distance)?;
        engine::apply_set_reflection_probe_blend_distance(self, blend_distance);
        Ok(())
    }

    /// This probe with the given blend distance.
    pub fn with_blend_distance(mut self, blend_distance: f32) -> Result<Self, Light3DError> {
        self.set_blend_distance(blend_distance)?;
        Ok(self)
    }

    pub fn box_projection(&self) -> bool {
        self.box_projection
    }

    pub fn set_box_projection(&mut self, box_projection: bool) {
        self.box_projection = box_projection;
    }

    #[must_use]
    pub fn with_box_projection(mut self, box_projection: bool) -> Self {
        self.box_projection = box_projection;
        self
    }

    pub fn importance(&self) -> i32 {
        self.importance
    }

    pub fn set_importance(&mut self, importance: i32) {
        self.importance = importance;
    }

    #[must_use]
    pub fn with_importance(mut self, importance: i32) -> Self {
        self.importance = importance;
        self
    }

    pub fn culling_mask(&self) -> RenderLayerMask {
        RenderLayerMask::new(self.culling_mask)
    }

    pub fn set_culling_mask(&mut self, culling_mask: RenderLayerMask) {
        self.culling_mask = culling_mask.value();
    }

    #[must_use]
    pub fn with_culling_mask(mut self, culling_mask: RenderLayerMask) -> Self {
        self.culling_mask = culling_mask.value();
        self
    }

    /// Request a complete realtime capture, coalescing repeated requests. An
    /// in-progress cycle finishes before the next requested cycle begins.
    pub(crate) fn request_capture(world: &mut acacia_ecs::World, entity: acacia_core::Entity) -> bool {
        if !world
            .get_component::<Self>(entity)
            .is_some_and(|probe| probe.mode == ReflectionProbeMode::Realtime)
        {
            return false;
        }
        let mut requests = world.remove_resource::<ReflectionProbeRequests>().unwrap_or_default();
        requests.0.insert(entity);
        world.insert_resource(requests);
        true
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
            desc::enum_field_type!(vec!["OnLoad".into(), "EveryFrame".into(), "OnDemand".into()]),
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
    registry.register_with_default_component_descriptor::<ReflectionProbe>("ReflectionProbe", descriptor);
}

#[cfg(test)]
#[path = "tests/reflection/mod.rs"]
mod tests;
