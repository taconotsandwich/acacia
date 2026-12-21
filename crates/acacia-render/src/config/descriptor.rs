//! What a package declares of each render feature it registers: the
//! authored asset type that names it, the camera kinds it serves, its
//! settings schema, the rendering paths it draws on and where it draws.

use std::sync::Arc;

use acacia_binary::Table;
use acacia_core::{SettingBlend, SettingBlock, SettingSchema, SettingValueKind};

use super::FeatureSettingError;
use super::settings::settings_block;
use crate::material::MaterialPassTag;
use crate::{CameraSourceKind, NativeRenderFeature, RenderPassEvent, RenderingPaths};

/// A render feature as its package registers it with its constructor.
/// Built with [`new`](Self::new) and the `with_*` methods; a feature with
/// no settings has an empty schema named by its id.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderFeatureDescriptor {
    id: &'static str,
    asset_type: &'static str,
    kinds: Vec<CameraSourceKind>,
    settings: Arc<SettingSchema>,
    rendering_paths: RenderingPaths,
    event: Option<RenderPassEvent>,
    order: i32,
    zone_override: Option<String>,
    yields_to: Option<&'static str>,
    drawn_pass_tags: Vec<MaterialPassTag>,
}

impl RenderFeatureDescriptor {
    /// The feature `id`, authored as an asset of type `asset_type`, for
    /// every camera kind and rendering path, with no settings, drawing at no
    /// event and order 0.
    #[must_use]
    pub fn new(id: &'static str, asset_type: &'static str) -> Self {
        Self {
            id,
            asset_type,
            kinds: vec![CameraSourceKind::Camera3D, CameraSourceKind::Camera2D],
            settings: Arc::new(SettingSchema {
                type_name: id.to_owned(),
                fields: Vec::new(),
            }),
            rendering_paths: RenderingPaths::ALL,
            event: None,
            order: 0,
            zone_override: None,
            yields_to: None,
            drawn_pass_tags: Vec::new(),
        }
    }

    /// The descriptor of `feature`, authored as an asset of type
    /// `asset_type`, for every camera kind: its id, settings schema,
    /// rendering paths, event and order are the feature's own.
    #[must_use]
    pub fn from_feature(feature: &dyn NativeRenderFeature, asset_type: &'static str) -> Self {
        let descriptor = Self::new(feature.id(), asset_type)
            .with_settings(feature.settings_schema())
            .with_rendering_paths(feature.rendering_paths())
            .with_order(feature.order());
        match feature.event() {
            Some(event) => descriptor.with_event(event),
            None => descriptor,
        }
    }

    /// Serving only the camera kinds in `kinds`.
    #[must_use]
    pub fn with_kinds(mut self, kinds: &[CameraSourceKind]) -> Self {
        self.kinds = kinds.to_vec();
        self
    }

    /// With the settings `schema` describes.
    #[must_use]
    pub fn with_settings(mut self, schema: SettingSchema) -> Self {
        self.settings = Arc::new(schema);
        self
    }

    /// Drawing only on the rendering paths in `paths`.
    #[must_use]
    pub fn with_rendering_paths(mut self, paths: RenderingPaths) -> Self {
        self.rendering_paths = paths;
        self
    }

    /// Drawing at `event` by default.
    #[must_use]
    pub fn with_event(mut self, event: RenderPassEvent) -> Self {
        self.event = Some(event);
        self
    }

    /// Drawing at `order` within its event by default.
    #[must_use]
    pub fn with_order(mut self, order: i32) -> Self {
        self.order = order;
        self
    }

    /// The default the feature `alternative` replaces: a renderer that
    /// names `alternative` and not this feature turns this one off, and a
    /// renderer that names neither turns this one on and `alternative` off.
    #[must_use]
    pub fn with_yields_to(mut self, alternative: &'static str) -> Self {
        self.yields_to = Some(alternative);
        self
    }

    /// Blended by the zone override `zone`. Each of its fields must be one
    /// this feature's settings blend by `Lerp`, of the same kind, or the
    /// `Bool` field `enabled` that turns the feature on and off.
    pub fn with_zone_override(mut self, zone: &SettingSchema) -> Result<Self, FeatureSettingError> {
        for field in &zone.fields {
            if field.name == "enabled" && field.value_kind == SettingValueKind::Bool {
                continue;
            }
            let blended = self
                .settings
                .field_index(&field.name)
                .map(|index| &self.settings.fields[index])
                .is_some_and(|own| own.blend == SettingBlend::Lerp && own.value_kind == field.value_kind);
            if !blended {
                return Err(FeatureSettingError::UnblendableOverride {
                    zone: zone.type_name.clone(),
                    schema: self.settings.type_name.clone(),
                    key: field.name.clone(),
                });
            }
        }
        self.zone_override = Some(zone.type_name.clone());
        Ok(self)
    }

    /// Custom material pass tags this feature draws in addition to the
    /// built-in tags.
    #[must_use]
    pub fn with_drawn_pass_tags(mut self, tags: impl IntoIterator<Item = MaterialPassTag>) -> Self {
        for tag in tags {
            if !self.drawn_pass_tags.contains(&tag) {
                self.drawn_pass_tags.push(tag);
            }
        }
        self
    }

    /// The feature id.
    #[must_use]
    pub fn id(&self) -> &'static str {
        self.id
    }

    /// The type of the authored feature asset that names this feature.
    #[must_use]
    pub fn asset_type(&self) -> &'static str {
        self.asset_type
    }

    /// The camera kinds this feature serves.
    #[must_use]
    pub fn kinds(&self) -> &[CameraSourceKind] {
        &self.kinds
    }

    /// Whether this feature serves cameras of `kind`.
    #[must_use]
    pub fn serves(&self, kind: CameraSourceKind) -> bool {
        self.kinds.contains(&kind)
    }

    /// The schema of this feature's settings.
    #[must_use]
    pub fn settings_schema(&self) -> &Arc<SettingSchema> {
        &self.settings
    }

    /// The rendering paths this feature draws on.
    #[must_use]
    pub fn rendering_paths(&self) -> RenderingPaths {
        self.rendering_paths
    }

    /// The event this feature draws at by default, if any.
    #[must_use]
    pub fn event(&self) -> Option<RenderPassEvent> {
        self.event
    }

    /// This feature's order within its event by default.
    #[must_use]
    pub fn order(&self) -> i32 {
        self.order
    }

    /// The type name of the zone override that blends this feature, if any.
    #[must_use]
    pub fn zone_override(&self) -> Option<&str> {
        self.zone_override.as_deref()
    }

    /// The feature that replaces this default when a renderer names it, if
    /// any ([`with_yields_to`](Self::with_yields_to)).
    #[must_use]
    pub fn yields_to(&self) -> Option<&'static str> {
        self.yields_to
    }

    /// Custom material pass tags this feature declares it draws.
    #[must_use]
    pub fn drawn_pass_tags(&self) -> &[MaterialPassTag] {
        &self.drawn_pass_tags
    }

    /// `table` read against this feature's settings schema.
    pub fn settings_block(&self, table: &Table) -> Result<SettingBlock, FeatureSettingError> {
        settings_block(&self.settings, table)
    }
}

#[cfg(test)]
#[path = "../tests/config/descriptor/mod.rs"]
mod tests;
