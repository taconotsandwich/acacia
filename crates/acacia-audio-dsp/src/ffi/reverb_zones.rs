use crate::reverb_zone::invalid;
use crate::{ReverbZone, ReverbZoneBounds};
use acacia_audio_core::{AudioError, BusId};
use acacia_scripting_core::FfiAudioReverbZone;
use glam::{Quat, Vec3};

impl TryFrom<FfiAudioReverbZone> for ReverbZone {
    type Error = AudioError;
    fn try_from(value: FfiAudioReverbZone) -> Result<Self, Self::Error> {
        let center = Vec3::new(value.center_x, value.center_y, value.center_z);
        let bounds = match value.shape {
            0 => ReverbZoneBounds::Sphere {
                center,
                radius: value.size_x,
            },
            1 => ReverbZoneBounds::Box {
                center,
                half_extents: Vec3::new(value.size_x, value.size_y, value.size_z),
                rotation: Quat::from_xyzw(
                    value.rotation_x,
                    value.rotation_y,
                    value.rotation_z,
                    value.rotation_w,
                ),
            },
            _ => return Err(invalid("shape must be sphere (0) or box (1)")),
        };
        if value.enabled > 1 {
            return Err(invalid("enabled must be zero or one"));
        }
        let zone = Self {
            bounds,
            bus: BusId(value.bus),
            level: value.level,
            blend_distance: value.blend_distance,
            fade_seconds: value.fade_seconds,
            priority: value.priority,
            listener_mask: value.listener_mask,
            enabled: value.enabled != 0,
        };
        zone.validate()?;
        Ok(zone)
    }
}

impl From<ReverbZone> for FfiAudioReverbZone {
    fn from(value: ReverbZone) -> Self {
        let (shape, center, size, rotation) = match value.bounds {
            ReverbZoneBounds::Sphere { center, radius } => {
                (0, center, Vec3::new(radius, 0.0, 0.0), Quat::IDENTITY)
            }
            ReverbZoneBounds::Box {
                center,
                half_extents,
                rotation,
            } => (1, center, half_extents, rotation),
        };
        Self {
            center_x: center.x,
            center_y: center.y,
            center_z: center.z,
            size_x: size.x,
            size_y: size.y,
            size_z: size.z,
            rotation_x: rotation.x,
            rotation_y: rotation.y,
            rotation_z: rotation.z,
            rotation_w: rotation.w,
            bus: value.bus.0,
            level: value.level,
            blend_distance: value.blend_distance,
            fade_seconds: value.fade_seconds,
            priority: value.priority,
            listener_mask: value.listener_mask,
            enabled: u8::from(value.enabled),
            shape,
        }
    }
}
