use std::collections::HashSet;

use acacia_binary::{Table, Value};

use super::catalog::{authored_feature_descriptor, normalize_feature_settings};
use super::validation::{validate_authored_pipeline_order, validate_renderer_asset_type};
use super::{
    AuthoredFeatureDomain, FeatureConfig, PipelineConfig, RenderTargetConfig, RendererContext,
};

pub fn compile_authored_renderer<F>(
    renderer: &Table,
    mut resolve_feature: F,
) -> Result<PipelineConfig, String>
where
    F: FnMut(&str) -> Result<Table, String>,
{
    let asset_type = required_string(renderer, "type")?;
    let asset_type = short_type(asset_type);
    let context = match asset_type {
        "AcaciaRendererAsset3D" => RendererContext::Renderer3D,
        "AcaciaRendererAsset2D" => RendererContext::Renderer2D,
        "AcaciaRendererAsset" => {
            return Err(
                "AcaciaRendererAsset is abstract; use AcaciaRendererAsset3D or AcaciaRendererAsset2D"
                    .to_string(),
            )
        }
        other => {
            return Err(format!(
                "unsupported renderer asset type \"{other}\"; expected AcaciaRendererAsset3D or AcaciaRendererAsset2D"
            ))
        }
    };
    reject_unknown_renderer_fields(renderer, context)?;

    let rendering_path = if context == RendererContext::Renderer3D {
        Some(renderer_integer(renderer, "rendering_path", 0)?)
    } else {
        None
    };
    if rendering_path.is_some_and(|path| !(0..=2).contains(&path)) {
        return Err("renderer rendering_path must be 0, 1, or 2".to_string());
    }

    let feature_refs = feature_references(renderer)?;
    let mut seen_refs = HashSet::new();
    let mut seen_ids = HashSet::new();
    let mut compiled = Vec::with_capacity(feature_refs.len());
    for (source_index, feature_ref) in feature_refs.into_iter().enumerate() {
        if !seen_refs.insert(feature_ref.to_string()) {
            return Err(format!(
                "renderer feature asset \"{feature_ref}\" is listed more than once"
            ));
        }
        let feature = resolve_feature(feature_ref).map_err(|error| {
            format!("renderer feature asset \"{feature_ref}\" failed to resolve: {error}")
        })?;
        let authored_type = required_string(&feature, "type")?;
        let descriptor = authored_feature_descriptor(authored_type).ok_or_else(|| {
            format!("renderer feature asset \"{feature_ref}\" has unknown type \"{authored_type}\"")
        })?;
        validate_feature_domain(context, descriptor.domain, feature_ref, authored_type)?;
        if !seen_ids.insert(descriptor.feature_id) {
            return Err(format!(
                "renderer feature ID \"{}\" is listed more than once",
                descriptor.feature_id
            ));
        }

        let enabled = optional_bool(&feature, "enabled", true)?;
        if enabled && !descriptor.replacement_supported {
            return Err(format!(
                "renderer feature asset \"{feature_ref}\" uses unsupported feature \"{}\"",
                descriptor.feature_id
            ));
        }
        let order = renderer_integer(&feature, "order", 0)?;
        if order < 0 {
            return Err(format!(
                "renderer feature asset \"{feature_ref}\" has negative order {order}"
            ));
        }
        let settings = normalize_feature_settings(descriptor, &feature).map_err(|error| {
            format!("renderer feature asset \"{feature_ref}\" is invalid: {error}")
        })?;
        compiled.push((
            order,
            source_index,
            FeatureConfig {
                id: descriptor.feature_id.to_string(),
                enabled,
                settings,
            },
        ));
    }
    compiled.sort_by_key(|(order, source_index, _)| (*order, *source_index));

    let config = PipelineConfig {
        asset_type: Some(asset_type.to_string()),
        rendering_path,
        render_target: compile_render_target(renderer)?,
        features: compiled
            .into_iter()
            .map(|(_, _, feature)| feature)
            .collect(),
    };
    validate_renderer_asset_type(&config)?;
    validate_authored_pipeline_order(&config)?;
    Ok(config)
}

fn validate_feature_domain(
    context: RendererContext,
    domain: AuthoredFeatureDomain,
    feature_ref: &str,
    authored_type: &str,
) -> Result<(), String> {
    let valid = matches!(domain, AuthoredFeatureDomain::Shared)
        || matches!(
            (context, domain),
            (
                RendererContext::Renderer3D,
                AuthoredFeatureDomain::Renderer3D
            ) | (
                RendererContext::Renderer2D,
                AuthoredFeatureDomain::Renderer2D
            )
        );
    if valid {
        return Ok(());
    }
    let renderer = match context {
        RendererContext::Renderer3D => "AcaciaRendererAsset3D",
        RendererContext::Renderer2D => "AcaciaRendererAsset2D",
    };
    Err(format!(
        "renderer feature asset \"{feature_ref}\" of type \"{authored_type}\" cannot be used by {renderer}"
    ))
}

fn compile_render_target(renderer: &Table) -> Result<RenderTargetConfig, String> {
    let render_scale = renderer_number(renderer, "render_scale", 1.0)?;
    if !render_scale.is_finite() || render_scale <= 0.0 {
        return Err("renderer render_scale must be finite and greater than zero".to_string());
    }
    let sample_count = u32::try_from(renderer_integer(renderer, "sample_count", 1)?)
        .map_err(|_| "renderer sample_count must be 1, 2, 4, or 8".to_string())?;
    if !matches!(sample_count, 1 | 2 | 4 | 8) {
        return Err(format!(
            "renderer sample_count must be 1, 2, 4, or 8, got {sample_count}"
        ));
    }
    Ok(RenderTargetConfig {
        render_scale: Some(render_scale),
        hdr_format: Some(enum_token(
            renderer,
            "hdr_format",
            &["rgba16_float", "rgba32_float", "rg11b10_ufloat"],
        )?),
        ldr_format: Some(enum_token(
            renderer,
            "ldr_format",
            &[
                "rgba8_unorm_srgb",
                "bgra8_unorm_srgb",
                "rgba8_unorm",
                "bgra8_unorm",
            ],
        )?),
        depth_format: Some(enum_token(
            renderer,
            "depth_format",
            &["depth32_float", "depth24_plus", "depth24_plus_stencil8"],
        )?),
        sample_count: Some(sample_count),
    })
}

fn enum_token(renderer: &Table, key: &str, tokens: &[&str]) -> Result<String, String> {
    let index = usize::try_from(renderer_integer(renderer, key, 0)?)
        .map_err(|_| format!("renderer {key} has an invalid negative value"))?;
    tokens
        .get(index)
        .map(|token| (*token).to_string())
        .ok_or_else(|| format!("renderer {key} has unsupported value {index}"))
}

fn feature_references(renderer: &Table) -> Result<Vec<&str>, String> {
    let Some(value) = renderer.get("feature_assets") else {
        return Ok(Vec::new());
    };
    let Value::Array(values) = value else {
        return Err("renderer feature_assets must be an array".to_string());
    };
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let reference = value.as_str().ok_or_else(|| {
                format!("renderer feature_assets[{index}] must be a string asset reference")
            })?;
            if reference.trim().is_empty() {
                return Err(format!(
                    "renderer feature_assets[{index}] must not be empty"
                ));
            }
            Ok(reference)
        })
        .collect()
}

fn reject_unknown_renderer_fields(
    renderer: &Table,
    context: RendererContext,
) -> Result<(), String> {
    const SHARED: &[&str] = &[
        "type",
        "render_scale",
        "hdr_format",
        "ldr_format",
        "depth_format",
        "sample_count",
        "feature_assets",
    ];
    const RENDERER_3D_ONLY: &[&str] = &["rendering_path"];

    for key in renderer.keys() {
        if SHARED.contains(&key.as_str()) {
            continue;
        }
        if RENDERER_3D_ONLY.contains(&key.as_str()) {
            if context == RendererContext::Renderer3D {
                continue;
            }
            return Err(
                "renderer field \"rendering_path\" is only valid on AcaciaRendererAsset3D"
                    .to_string(),
            );
        }
        return Err(format!("renderer asset has unknown field \"{key}\""));
    }
    Ok(())
}

fn required_string<'a>(table: &'a Table, key: &str) -> Result<&'a str, String> {
    table
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| format!("field \"{key}\" must be a non-empty string"))
}

fn optional_bool(table: &Table, key: &str, default: bool) -> Result<bool, String> {
    match table.get(key) {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| format!("field \"{key}\" must be a boolean")),
        None => Ok(default),
    }
}

fn renderer_integer(table: &Table, key: &str, default: i64) -> Result<i64, String> {
    match table.get(key) {
        Some(value) => value
            .as_integer()
            .ok_or_else(|| format!("field \"{key}\" must be an integer")),
        None => Ok(default),
    }
}

fn renderer_number(table: &Table, key: &str, default: f32) -> Result<f32, String> {
    match table.get(key) {
        Some(value) => value
            .as_float()
            .map(|value| value as f32)
            .or_else(|| value.as_integer().map(|value| value as f32))
            .ok_or_else(|| format!("field \"{key}\" must be a number")),
        None => Ok(default),
    }
}

fn short_type(authored_type: &str) -> &str {
    authored_type
        .strip_prefix("Acacia.Engine.")
        .unwrap_or(authored_type)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(source: &str) -> Table {
        toml::from_str(source).unwrap()
    }

    #[test]
    fn compiles_resolved_2d_features_in_authored_order() {
        let renderer = table(
            r#"
type = "AcaciaRendererAsset2D"
feature_assets = ["render", "overlay"]
"#,
        );
        let config = compile_authored_renderer(&renderer, |reference| match reference {
            "render" => Ok(table("type = \"AcaciaRenderFeature2D\"\norder = 10")),
            "overlay" => Ok(table("type = \"AcaciaUiOverlayFeature\"\norder = 20")),
            _ => unreachable!(),
        })
        .unwrap();

        assert_eq!(config.asset_type.as_deref(), Some("AcaciaRendererAsset2D"));
        assert_eq!(config.features[0].id, "acacia::render2d");
        assert_eq!(config.features[1].id, "acacia::ui_overlay");
        assert_eq!(
            config.render_target.ldr_format.as_deref(),
            Some("rgba8_unorm_srgb")
        );
    }

    #[test]
    fn rejects_unknown_and_cross_dimension_features() {
        let renderer = table(
            r#"
type = "AcaciaRendererAsset2D"
feature_assets = ["feature"]
"#,
        );
        let error =
            compile_authored_renderer(&renderer, |_| Ok(table("type = \"AcaciaGBufferFeature\"")))
                .unwrap_err();
        assert!(error.contains("cannot be used by AcaciaRendererAsset2D"));

        let error =
            compile_authored_renderer(&renderer, |_| Ok(table("type = \"MysteryFeature\"")))
                .unwrap_err();
        assert!(error.contains("unknown type"));
    }

    #[test]
    fn rejects_rendering_path_on_2d_renderer() {
        let renderer = table(
            r#"
type = "AcaciaRendererAsset2D"
rendering_path = 2
"#,
        );
        let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

        assert!(error.contains("only valid on AcaciaRendererAsset3D"));
    }

    #[test]
    fn compiles_2d_renderer_without_rendering_path() {
        let renderer = table(
            r#"
type = "AcaciaRendererAsset2D"
"#,
        );
        let config = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap();

        assert_eq!(config.rendering_path, None);
    }

    #[test]
    fn compiles_3d_renderer_with_rendering_path() {
        let renderer = table(
            r#"
type = "AcaciaRendererAsset3D"
rendering_path = 2
"#,
        );
        let config = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap();

        assert_eq!(config.rendering_path, Some(2));
    }

    #[test]
    fn rejects_unknown_renderer_field_for_both_dimensions() {
        for asset_type in ["AcaciaRendererAsset2D", "AcaciaRendererAsset3D"] {
            let renderer = table(&format!("type = \"{asset_type}\"\nmystery = true"));
            let error = compile_authored_renderer(&renderer, |_| unreachable!()).unwrap_err();

            assert_eq!(error, "renderer asset has unknown field \"mystery\"");
        }
    }

    #[test]
    fn applies_catalog_defaults_and_rejects_invalid_settings() {
        let renderer = table(
            r#"
type = "AcaciaRendererAsset3D"
feature_assets = ["bloom"]
"#,
        );
        let config =
            compile_authored_renderer(&renderer, |_| Ok(table("type = \"AcaciaBloomFeature\"")))
                .unwrap();
        assert_eq!(
            config.features[0]
                .settings
                .get("max_iterations")
                .and_then(Value::as_integer),
            Some(6)
        );

        let error = compile_authored_renderer(&renderer, |_| {
            Ok(table("type = \"AcaciaBloomFeature\"\nscatter = 2.0"))
        })
        .unwrap_err();
        assert!(error.contains("scatter"));
    }
}
