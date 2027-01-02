//! The exposure a zone overrides for the 3D cameras it reaches.

use acacia_core::engine::ToGlam;
use acacia_core::{Entity, SettingOverride};
use acacia_ecs::{World, WorldTransform3D};
use acacia_zone::engine::query_zones_3d;

use super::ExposureSettings;
use crate::camera3d::Camera3D;

/// The exposure a zone sets for the 3D cameras it reaches on their zone
/// layers. Each parameter it overrides blends toward the zone's value by the
/// zone's blend factor, as every zone override does; the rest keep the
/// camera's own.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(
    type_name = "acacia.render3d.Exposure",
    resolve_mode = Ordered,
    conflicts = ExposureOverride::conflicting_fields
)]
pub struct ExposureOverride {
    /// The EV100 a Fixed camera exposes at, and an Automatic one starts from.
    #[zone_field(blend = Lerp, units = "EV100")]
    pub ev100: SettingOverride<f32>,
    /// Stops added to the exposure in every mode.
    #[zone_field(blend = Lerp, units = "stops")]
    pub compensation: SettingOverride<f32>,
    /// The darkest EV100 automatic exposure goes to.
    #[zone_field(blend = Lerp, units = "EV100")]
    pub min_ev100: SettingOverride<f32>,
    /// The brightest EV100 automatic exposure goes to.
    #[zone_field(blend = Lerp, units = "EV100")]
    pub max_ev100: SettingOverride<f32>,
}

impl ExposureOverride {
    pub fn inherit(ev100: f32, compensation: f32, min_ev100: f32, max_ev100: f32) -> Self {
        Self {
            ev100: SettingOverride::inherit(ev100),
            compensation: SettingOverride::inherit(compensation),
            min_ev100: SettingOverride::inherit(min_ev100),
            max_ev100: SettingOverride::inherit(max_ev100),
        }
    }
    /// The automatic range needs its darkest EV100 at most at its brightest.
    fn conflicting_fields(&self) -> &'static [&'static str] {
        if self.min_ev100.value > self.max_ev100.value {
            &["min_ev100", "max_ev100"]
        } else {
            &[]
        }
    }

    /// The override that sets nothing and holds `settings`' values.
    pub(crate) fn from_base(settings: &ExposureSettings) -> Self {
        Self {
            ev100: SettingOverride::inherit(settings.ev100),
            compensation: SettingOverride::inherit(settings.compensation),
            min_ev100: SettingOverride::inherit(settings.min_ev100),
            max_ev100: SettingOverride::inherit(settings.max_ev100),
        }
    }

    /// `settings` with this override's values.
    fn applied_to(&self, settings: ExposureSettings) -> ExposureSettings {
        ExposureSettings {
            ev100: self.ev100.value,
            compensation: self.compensation.value,
            min_ev100: self.min_ev100.value,
            max_ev100: self.max_ev100.value,
            ..settings
        }
    }

    /// This override with `ev100` set.
    #[must_use]
    pub fn with_ev100(mut self, ev100: SettingOverride<f32>) -> Self {
        self.ev100 = ev100;
        self
    }

    /// This override with `compensation` set.
    #[must_use]
    pub fn with_compensation(mut self, compensation: SettingOverride<f32>) -> Self {
        self.compensation = compensation;
        self
    }

    /// This override with `min_ev100` set.
    #[must_use]
    pub fn with_min_ev100(mut self, min_ev100: SettingOverride<f32>) -> Self {
        self.min_ev100 = min_ev100;
        self
    }

    /// This override with `max_ev100` set.
    #[must_use]
    pub fn with_max_ev100(mut self, max_ev100: SettingOverride<f32>) -> Self {
        self.max_ev100 = max_ev100;
        self
    }
}

impl Default for ExposureOverride {
    fn default() -> Self {
        Self::from_base(&ExposureSettings::default())
    }
}

/// Resolves a camera's 3D zone query from its [`Camera3D::zone_anchor`] when
/// active with a finite `WorldTransform3D`, falling back with a diagnostic to
/// the camera's own transform position.
pub fn camera_3d_zone_query(
    world: &World,
    entity: Entity,
    camera: &Camera3D,
    camera_position: Option<glam::Vec3>,
) -> (Option<acacia_zone::ZoneQuery>, Option<Entity>) {
    let layers = camera.zone_layers();
    if let Some(anchor) = camera.zone_anchor {
        if let Some(anchor_tx) = world.query_one::<&WorldTransform3D, acacia_ecs::Active, ()>(anchor) {
            let pos = anchor_tx.get().position();
            match query_zones_3d(world, pos.to_glam(), layers) {
                Ok(query) => return (Some(acacia_zone::ZoneQuery::Query3D(query)), Some(anchor)),
                Err(err) => {
                    tracing::warn!(
                        target: "acacia_render3d",
                        camera = ?entity,
                        anchor = ?anchor,
                        %err,
                        "camera3d zone anchor has invalid transform position; falling back to camera transform"
                    );
                }
            }
        } else {
            tracing::warn!(
                target: "acacia_render3d",
                camera = ?entity,
                anchor = ?anchor,
                "camera3d zone anchor missing/inactive or without WorldTransform3D; \
                 falling back to camera transform"
            );
        }
    }
    let camera_pos = camera_position.or_else(|| {
        (world
            .query_one::<&WorldTransform3D, acacia_ecs::Active, ()>(entity)
            .map(|tx| tx.get().position()))
        .to_glam()
    });
    let Some(pos) = camera_pos else {
        return (None, None);
    };
    match query_zones_3d(world, pos, layers) {
        Ok(query) => (Some(acacia_zone::ZoneQuery::Query3D(query)), None),
        Err(err) => {
            tracing::warn!(
                target: "acacia_render3d",
                camera = ?entity,
                %err,
                "camera3d transform position is invalid for zone query"
            );
            (None, None)
        }
    }
}

impl Camera3D {
    /// Returns this camera's exposure settings with overrides from `query`
    /// blended in, or its authored exposure settings when `query` is absent.
    pub fn resolve_exposure(&self, query: Option<&acacia_zone::ZoneQuery>) -> ExposureSettings {
        let Some(query) = query else {
            return self.exposure;
        };
        let base = ExposureOverride::from_base(&self.exposure);
        match acacia_zone::engine::zone_query_resolve_override(query, base) {
            Ok(resolved) => resolved.applied_to(self.exposure),
            Err(err) => {
                if err.code != acacia_zone::ZoneErrorCode::UnknownType {
                    tracing::warn!(
                        target: "acacia_render3d",
                        %err,
                        "camera3d exposure zone evaluation failed; using camera exposure settings"
                    );
                }
                self.exposure
            }
        }
    }
}
