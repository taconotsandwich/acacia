use std::collections::HashSet;

use acacia_binary::{Table, Value};

use super::catalog::{authored_feature_descriptor, normalize_feature_settings};
use super::validation::{validate_authored_pipeline_order, validate_renderer_asset_type};
use super::{
    AcaciaRenderFeatureConfig, AcaciaRendererConfig, AcaciaRendererContext, AuthoredFeatureDomain, RenderConfigError,
};
use crate::RenderingPath;

pub fn compile_authored_renderer<F>(
    renderer: &Table,
    mut resolve_feature: F,
) -> Result<AcaciaRendererConfig, RenderConfigError>
where
    F: FnMut(&str) -> Result<Table, Box<dyn std::error::Error + Send + Sync>>,
{
    let asset_type = required_string(renderer, "type")?;
    let asset_type = short_type(asset_type);
    let context = match asset_type {
        "AcaciaRenderer3DAsset" => AcaciaRendererContext::Renderer3D,
        "AcaciaRenderer2DAsset" => AcaciaRendererContext::Renderer2D,
        "AcaciaRendererAsset" => {
            return Err(RenderConfigError::AbstractRendererAssetType);
        }
        other => {
            return Err(RenderConfigError::UnsupportedRendererAssetType {
                asset_type: other.to_owned(),
            });
        }
    };
    reject_unknown_renderer_fields(renderer, context)?;

    let rendering_path = if context == AcaciaRendererContext::Renderer3D {
        Some(renderer_integer(
            renderer,
            "rendering_path",
            RenderingPath::default().authored(),
        )?)
    } else {
        None
    };
    if rendering_path.is_some_and(|path| RenderingPath::from_authored(path).is_none()) {
        return Err(RenderConfigError::InvalidCompilerRenderingPath);
    }
    let isometric_angle = if context == AcaciaRendererContext::Renderer2D {
        Some(renderer_number(renderer, "isometric_angle", 45.0)?)
    } else {
        None
    };
    if let Some(angle) = isometric_angle
        && (!angle.is_finite() || !(0.0..=90.0).contains(&angle))
    {
        return Err(RenderConfigError::InvalidIsometricAngle { angle });
    }

    let feature_refs = feature_references(renderer)?;
    let mut seen_refs = HashSet::new();
    let mut seen_ids = HashSet::new();
    let mut compiled = Vec::with_capacity(feature_refs.len());
    for (source_index, feature_ref) in feature_refs.into_iter().enumerate() {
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
        let descriptor =
            authored_feature_descriptor(authored_type).ok_or_else(|| RenderConfigError::UnknownFeatureAssetType {
                reference: feature_ref.to_owned(),
                authored_type: authored_type.to_owned(),
            })?;
        validate_feature_domain(context, descriptor.domain, feature_ref, authored_type)?;
        if !seen_ids.insert(descriptor.feature_id) {
            return Err(RenderConfigError::DuplicateFeatureId {
                feature_id: descriptor.feature_id,
            });
        }

        let enabled = optional_bool(&feature, "enabled", true)?;
        if enabled && !descriptor.replacement_supported {
            return Err(RenderConfigError::UnsupportedFeature {
                reference: feature_ref.to_owned(),
                feature_id: descriptor.feature_id,
            });
        }
        let order = renderer_integer(&feature, "order", 0)?;
        if order < 0 {
            return Err(RenderConfigError::NegativeFeatureOrder {
                reference: feature_ref.to_owned(),
                order,
            });
        }
        let settings = normalize_feature_settings(descriptor, &feature).map_err(|source| {
            RenderConfigError::InvalidFeatureSettings {
                reference: feature_ref.to_owned(),
                source,
            }
        })?;
        compiled.push((
            order,
            source_index,
            AcaciaRenderFeatureConfig {
                id: descriptor.feature_id.to_string(),
                enabled,
                settings,
            },
        ));
    }
    compiled.sort_by_key(|(order, source_index, _)| (*order, *source_index));

    let config = AcaciaRendererConfig {
        asset_type: Some(asset_type.to_string()),
        rendering_path,
        isometric_angle,
        features: compiled.into_iter().map(|(_, _, feature)| feature).collect(),
    };
    validate_renderer_asset_type(&config)?;
    validate_authored_pipeline_order(&config)?;
    Ok(config)
}

fn validate_feature_domain(
    context: AcaciaRendererContext,
    domain: AuthoredFeatureDomain,
    feature_ref: &str,
    authored_type: &str,
) -> Result<(), RenderConfigError> {
    let valid = matches!(domain, AuthoredFeatureDomain::Shared)
        || matches!(
            (context, domain),
            (AcaciaRendererContext::Renderer3D, AuthoredFeatureDomain::Renderer3D)
                | (AcaciaRendererContext::Renderer2D, AuthoredFeatureDomain::Renderer2D)
        );
    if valid {
        return Ok(());
    }
    let renderer = match context {
        AcaciaRendererContext::Renderer3D => "AcaciaRenderer3DAsset",
        AcaciaRendererContext::Renderer2D => "AcaciaRenderer2DAsset",
    };
    Err(RenderConfigError::IncompatibleFeatureDomain {
        reference: feature_ref.to_owned(),
        authored_type: authored_type.to_owned(),
        renderer,
    })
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

fn reject_unknown_renderer_fields(renderer: &Table, context: AcaciaRendererContext) -> Result<(), RenderConfigError> {
    const SHARED: &[&str] = &["type", "feature_assets"];
    const RENDERER_3D_ONLY: &[&str] = &["rendering_path"];
    const RENDERER_2D_ONLY: &[&str] = &["isometric_angle"];

    for key in renderer.keys() {
        if SHARED.contains(&key.as_str()) {
            continue;
        }
        if RENDERER_3D_ONLY.contains(&key.as_str()) {
            if context == AcaciaRendererContext::Renderer3D {
                continue;
            }
            return Err(RenderConfigError::RendererFieldWrongType {
                field: key.clone(),
                renderer: "AcaciaRenderer3DAsset",
            });
        }
        if RENDERER_2D_ONLY.contains(&key.as_str()) {
            if context == AcaciaRendererContext::Renderer2D {
                continue;
            }
            return Err(RenderConfigError::RendererFieldWrongType {
                field: key.clone(),
                renderer: "AcaciaRenderer2DAsset",
            });
        }
        return Err(RenderConfigError::UnknownRendererField { field: key.clone() });
    }
    Ok(())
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
    authored_type.strip_prefix("Acacia.Engine.").unwrap_or(authored_type)
}

#[cfg(test)]
#[path = "../tests/config/compiler/mod.rs"]
mod tests;
