use std::collections::HashSet;

use acacia_binary::{Table, Value};
use serde::Deserialize;

use super::settings::{settings_block, settings_table};
use super::validation::validate_renderer_asset_type;
use super::{AcaciaRenderFeatureConfig, AcaciaRendererConfig, RenderConfigError, RenderFeatureConstructorRegistry};
use crate::{CameraSourceKind, RenderPassEvent, RenderingPath};

/// The keys of an authored feature asset that place and enable the feature
/// rather than set it.
const FEATURE_ENTRY_KEYS: [&str; 4] = ["type", "enabled", "event", "order"];

/// Compile the authored renderer `renderer` against the features and
/// renderer settings `registry` holds, resolving each feature asset it lists
/// through `resolve_feature`. Each feature's settings, and the renderer's
/// own settings, are checked against their schemas and written with every
/// field the asset leaves out at its default.
pub fn compile_authored_renderer<F>(
    renderer: &Table,
    registry: &RenderFeatureConstructorRegistry,
    mut resolve_feature: F,
) -> Result<AcaciaRendererConfig, RenderConfigError>
where
    F: FnMut(&str) -> Result<Table, Box<dyn std::error::Error + Send + Sync>>,
{
    let asset_type = required_string(renderer, "type")?;
    let asset_type = short_type(asset_type);
    let context = match asset_type {
        "AcaciaRenderer3DAsset" => CameraSourceKind::Camera3D,
        "AcaciaRenderer2DAsset" => CameraSourceKind::Camera2D,
        "AcaciaRendererAsset" => {
            return Err(RenderConfigError::AbstractRendererAssetType);
        }
        other => {
            return Err(RenderConfigError::UnsupportedRendererAssetType {
                asset_type: other.to_owned(),
            });
        }
    };
    let settings = renderer_settings(renderer, registry, context)?;

    let rendering_path = if context == CameraSourceKind::Camera3D {
        Some(renderer_integer(
            renderer,
            "rendering_path",
            crate::engine::rendering_path_authored(RenderingPath::default()),
        )?)
    } else {
        None
    };
    if rendering_path.is_some_and(|path| crate::engine::rendering_path_from_authored(path).is_none()) {
        return Err(RenderConfigError::InvalidCompilerRenderingPath);
    }

    let feature_refs = feature_references(renderer)?;
    let mut seen_refs = HashSet::new();
    let mut seen_ids = HashSet::new();
    let mut compiled = Vec::with_capacity(feature_refs.len());
    for feature_ref in feature_refs {
        if !seen_refs.insert(feature_ref.to_string()) {
            return Err(RenderConfigError::DuplicateFeatureAsset {
                reference: feature_ref.to_owned(),
            });
        }
        let feature =
            resolve_feature(feature_ref).map_err(|source| RenderConfigError::FeatureAssetResolutionFailed {
                reference: feature_ref.to_owned(),
                source,
            })?;
        let authored_type = required_string(&feature, "type")?;
        let descriptor = registry.descriptor_for_asset_type(authored_type).ok_or_else(|| {
            RenderConfigError::UnknownFeatureAssetType {
                reference: feature_ref.to_owned(),
                authored_type: authored_type.to_owned(),
            }
        })?;
        if !descriptor.serves(context) {
            return Err(RenderConfigError::IncompatibleFeatureDomain {
                reference: feature_ref.to_owned(),
                authored_type: authored_type.to_owned(),
                renderer: renderer_asset_type(context),
            });
        }
        if !seen_ids.insert(descriptor.id()) {
            return Err(RenderConfigError::DuplicateFeatureId {
                feature_id: descriptor.id(),
            });
        }

        let enabled = optional_bool(&feature, "enabled", true)?;
        let authored_settings: Table = feature
            .iter()
            .filter(|(key, _)| !FEATURE_ENTRY_KEYS.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        let invalid = |source| RenderConfigError::InvalidFeatureSettings {
            reference: feature_ref.to_owned(),
            source,
        };
        let block = descriptor.settings_block(&authored_settings).map_err(invalid)?;
        compiled.push(AcaciaRenderFeatureConfig {
            id: descriptor.id().to_string(),
            enabled,
            settings: settings_table(&block).map_err(invalid)?,
            event: feature_event(&feature, feature_ref)?,
            order: feature_order(&feature)?,
        });
    }

    let drawn_pass_tags = drawn_pass_tags(renderer)?;

    let config = AcaciaRendererConfig {
        asset_type: Some(asset_type.to_string()),
        rendering_path,
        settings,
        features: compiled,
        drawn_pass_tags,
    };
    validate_renderer_asset_type(&config)?;
    Ok(config)
}

/// The renderer settings of `renderer`, a renderer of camera kind `context`:
/// every key but those every renderer has and the 3D rendering path, read
/// against the kind's renderer settings schema and written with each field
/// at its value or default. A key only another kind's schema has is the
/// error that it belongs to that kind's renderer.
fn renderer_settings(
    renderer: &Table,
    registry: &RenderFeatureConstructorRegistry,
    context: CameraSourceKind,
) -> Result<Table, RenderConfigError> {
    const SHARED: &[&str] = &["type", "feature_assets", "drawn_pass_tags"];
    const RENDERER_3D_ONLY: &[&str] = &["rendering_path"];

    let schema = registry.renderer_settings(context);
    let mut authored = Table::new();
    for (key, value) in renderer {
        if SHARED.contains(&key.as_str()) {
            continue;
        }
        if RENDERER_3D_ONLY.contains(&key.as_str()) {
            if context == CameraSourceKind::Camera3D {
                continue;
            }
            return Err(RenderConfigError::RendererFieldWrongType {
                field: key.clone(),
                renderer: renderer_asset_type(CameraSourceKind::Camera3D),
            });
        }
        if schema.is_some_and(|schema| schema.field_index(key).is_some()) {
            authored.insert(key.clone(), value.clone());
            continue;
        }
        let other = [CameraSourceKind::Camera3D, CameraSourceKind::Camera2D]
            .into_iter()
            .filter(|kind| *kind != context)
            .find(|kind| {
                registry
                    .renderer_settings(*kind)
                    .is_some_and(|schema| schema.field_index(key).is_some())
            });
        return Err(match other {
            Some(kind) => RenderConfigError::RendererFieldWrongType {
                field: key.clone(),
                renderer: renderer_asset_type(kind),
            },
            None => RenderConfigError::UnknownRendererField { field: key.clone() },
        });
    }
    let Some(schema) = schema else {
        return Ok(Table::new());
    };
    let invalid = |source| RenderConfigError::InvalidRendererSettings { source };
    let block = settings_block(schema, &authored).map_err(invalid)?;
    settings_table(&block).map_err(invalid)
}

fn renderer_asset_type(kind: CameraSourceKind) -> &'static str {
    match kind {
        CameraSourceKind::Camera3D => "AcaciaRenderer3DAsset",
        CameraSourceKind::Camera2D => "AcaciaRenderer2DAsset",
    }
}

/// The event a feature asset places its feature at, saved by name, if it
/// names one.
fn feature_event(feature: &Table, reference: &str) -> Result<Option<RenderPassEvent>, RenderConfigError> {
    let Some(value) = feature.get("event") else {
        return Ok(None);
    };
    let name = value
        .as_str()
        .filter(|name| !name.trim().is_empty())
        .ok_or(RenderConfigError::ExpectedNonEmptyStringField { key: "event" })?;
    let deserializer = serde::de::value::StrDeserializer::<serde::de::value::Error>::new(name);
    RenderPassEvent::deserialize(deserializer)
        .map(Some)
        .map_err(|_| RenderConfigError::UnknownRenderPassEvent {
            reference: reference.to_owned(),
            name: name.to_owned(),
        })
}

/// The order a feature asset places its feature at within its event, if it
/// names one: a 32-bit integer.
fn feature_order(feature: &Table) -> Result<Option<i32>, RenderConfigError> {
    let Some(value) = feature.get("order") else {
        return Ok(None);
    };
    value
        .as_integer()
        .and_then(|order| i32::try_from(order).ok())
        .map(Some)
        .ok_or(RenderConfigError::ExpectedIntegerField { key: "order" })
}

fn drawn_pass_tags(renderer: &Table) -> Result<Vec<crate::material::MaterialPassTag>, RenderConfigError> {
    let Some(value) = renderer.get("drawn_pass_tags") else {
        return Ok(Vec::new());
    };
    let Value::Array(values) = value else {
        return Err(RenderConfigError::InvalidDrawnPassTagsField);
    };
    let mut tags = Vec::with_capacity(values.len());
    for (index, value) in values.iter().enumerate() {
        let name = value.as_str().ok_or(RenderConfigError::InvalidDrawnPassTag { index })?;
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(RenderConfigError::EmptyDrawnPassTag { index });
        }
        let tag = crate::material::MaterialPassTag::new(trimmed.to_owned());
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    Ok(tags)
}

fn feature_references(renderer: &Table) -> Result<Vec<&str>, RenderConfigError> {
    let Some(value) = renderer.get("feature_assets") else {
        return Ok(Vec::new());
    };
    let Value::Array(values) = value else {
        return Err(RenderConfigError::InvalidFeatureAssetsField);
    };
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let reference = value
                .as_str()
                .ok_or(RenderConfigError::InvalidFeatureAssetReference { index })?;
            if reference.trim().is_empty() {
                return Err(RenderConfigError::EmptyFeatureAssetReference { index });
            }
            Ok(reference)
        })
        .collect()
}

fn required_string<'a>(table: &'a Table, key: &'static str) -> Result<&'a str, RenderConfigError> {
    table
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or(RenderConfigError::ExpectedNonEmptyStringField { key })
}

fn optional_bool(table: &Table, key: &'static str, default: bool) -> Result<bool, RenderConfigError> {
    match table.get(key) {
        Some(value) => value.as_bool().ok_or(RenderConfigError::ExpectedBoolField { key }),
        None => Ok(default),
    }
}

pub(crate) fn renderer_integer(table: &Table, key: &'static str, default: i64) -> Result<i64, RenderConfigError> {
    match table.get(key) {
        Some(value) => value
            .as_integer()
            .ok_or(RenderConfigError::ExpectedIntegerField { key }),
        None => Ok(default),
    }
}

pub(crate) fn renderer_number(table: &Table, key: &'static str, default: f32) -> Result<f32, RenderConfigError> {
    match table.get(key) {
        Some(value) => value
            .as_float()
            .map(|value| value as f32)
            .or_else(|| value.as_integer().map(|value| value as f32))
            .ok_or(RenderConfigError::ExpectedNumberField { key }),
        None => Ok(default),
    }
}

fn short_type(authored_type: &str) -> &str {
    authored_type.rsplit('.').next().unwrap_or(authored_type)
}

#[cfg(test)]
#[path = "../tests/config/compiler/mod.rs"]
mod tests;
