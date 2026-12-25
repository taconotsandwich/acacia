use acacia_ecs::Component;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::engine;
use crate::error::Light3DError;

/// The most probes along one axis of a probe volume.
pub const MAX_PROBES_PER_AXIS: u32 = 64;

/// How a probe volume gets its lighting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProbeVolumeMode {
    /// Baked offline into the scene's lighting data.
    #[default]
    Baked,
}

/// A box of light probes on a uniform grid. The baked probes light
/// surfaces and dynamic objects inside the box with indirect diffuse light.
///
/// The box is centred on its node and turns with the node's rotation; the
/// node's scale does not apply, so the size stays in metres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct ProbeVolume {
    pub(crate) mode: ProbeVolumeMode,
    /// Full box dimensions in metres.
    pub(crate) size: Vec3,
    /// The distance between neighbouring probes the grid aims for, in
    /// metres.
    pub(crate) spacing: f32,
    /// The depth inside the box over which the volume fades out, in metres.
    pub(crate) blend_distance: f32,
    /// Where volumes overlap, the one with the higher priority wins.
    pub(crate) priority: i32,
}

impl Default for ProbeVolume {
    fn default() -> Self {
        Self {
            mode: ProbeVolumeMode::Baked,
            size: Vec3::splat(10.0),
            spacing: 1.0,
            blend_distance: 1.0,
            priority: 0,
        }
    }
}

impl ProbeVolume {
    pub fn mode(&self) -> ProbeVolumeMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: ProbeVolumeMode) {
        self.mode = mode;
    }

    #[must_use]
    pub fn with_mode(mut self, mode: ProbeVolumeMode) -> Self {
        self.mode = mode;
        self
    }

    pub fn size(&self) -> Vec3 {
        self.size
    }

    /// Set the size in metres. Refuses a side that is not a finite value
    /// above 0.
    pub fn set_size(&mut self, size: Vec3) -> Result<(), Light3DError> {
        let size = engine::check_set_probe_volume_size(self, size)?;
        engine::apply_set_probe_volume_size(self, size);
        Ok(())
    }

    /// This volume with the given size.
    pub fn with_size(mut self, size: Vec3) -> Result<Self, Light3DError> {
        self.set_size(size)?;
        Ok(self)
    }

    pub fn spacing(&self) -> f32 {
        self.spacing
    }

    /// Set the probe spacing in metres. Refuses anything but a
    /// finite value above 0.
    pub fn set_spacing(&mut self, spacing: f32) -> Result<(), Light3DError> {
        let spacing = engine::check_set_probe_volume_spacing(self, spacing)?;
        engine::apply_set_probe_volume_spacing(self, spacing);
        Ok(())
    }

    /// This volume with the given probe spacing.
    pub fn with_spacing(mut self, spacing: f32) -> Result<Self, Light3DError> {
        self.set_spacing(spacing)?;
        Ok(self)
    }

    pub fn blend_distance(&self) -> f32 {
        self.blend_distance
    }

    /// Set the blend distance in metres. Refuses a negative or
    /// non-finite value.
    pub fn set_blend_distance(&mut self, blend_distance: f32) -> Result<(), Light3DError> {
        let blend_distance = engine::check_set_probe_volume_blend_distance(self, blend_distance)?;
        engine::apply_set_probe_volume_blend_distance(self, blend_distance);
        Ok(())
    }

    /// This volume with the given blend distance.
    pub fn with_blend_distance(mut self, blend_distance: f32) -> Result<Self, Light3DError> {
        self.set_blend_distance(blend_distance)?;
        Ok(self)
    }

    pub fn priority(&self) -> i32 {
        self.priority
    }

    pub fn set_priority(&mut self, priority: i32) {
        self.priority = priority;
    }

    #[must_use]
    pub fn with_priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    /// Whether every setter would take the value the volume has. A volume
    /// loaded from a file goes through no setter.
    pub(crate) fn is_valid(&self) -> bool {
        engine::check_set_probe_volume_size(self, self.size).is_ok()
            && engine::check_set_probe_volume_spacing(self, self.spacing).is_ok()
            && engine::check_set_probe_volume_blend_distance(self, self.blend_distance).is_ok()
    }

    /// The probes along each axis: one on each face of the box and the
    /// spacing rounded to fit, between 2 and [`MAX_PROBES_PER_AXIS`].
    pub fn probe_counts(&self) -> [u32; 3] {
        // `as` saturates, and maps NaN to zero.
        (self.size / self.spacing)
            .to_array()
            .map(|cells| (cells.round() as u32).saturating_add(1).clamp(2, MAX_PROBES_PER_AXIS))
    }

    /// The position of every probe in the volume's frame, x fastest, then
    /// y, then z.
    pub(crate) fn probe_positions(&self) -> Vec<Vec3> {
        let [nx, ny, nz] = self.probe_counts();
        let step = self.size / Vec3::new((nx - 1) as f32, (ny - 1) as f32, (nz - 1) as f32);
        let corner = self.size * -0.5;
        let mut positions = Vec::with_capacity((nx * ny * nz) as usize);
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    positions.push(corner + Vec3::new(x as f32, y as f32, z as f32) * step);
                }
            }
        }
        positions
    }
}

pub fn register_probe_volume_descriptor(registry: &mut acacia_node::NodeComponentRegistry) {
    use acacia_api_desc as desc;
    let field = |name, _display, ty| desc::field_descriptor!(name, _display, ty);
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.render3d.ProbeVolume").unwrap(),
        "ProbeVolume",
        "Probe Volume",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    )
    .with_icon(desc::EditorIcons::LIGHT_BULB);
    descriptor.fields = vec![
        field("mode", "Mode", desc::enum_field_type!(vec!["Baked".into()])),
        field("size", "Size (m)", desc::FieldType::Vec3),
        field("spacing", "Spacing (m)", desc::FieldType::F32),
        field("blend_distance", "Blend Distance (m)", desc::FieldType::F32),
        field("priority", "Priority", desc::FieldType::I32),
    ];
    registry.register_with_default_component_descriptor::<ProbeVolume>("ProbeVolume", descriptor);
}

#[cfg(test)]
#[path = "tests/probe_volume/mod.rs"]
mod tests;
