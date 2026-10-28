//! Built-in first-party data schemas that are not harvested from project code.

use acacia_api_desc::{DescriptorKey, DescriptorRef, FieldType};

use super::{DataFieldDescriptor, DataTypeSchema};

/// Resolve an engine-owned data schema.
///
/// Built-ins are intentionally not merged into
/// [`super::DataAssetManifest::type_names`], so engine internals do not appear
/// in the project's "New Data Asset" menu.
pub fn builtin_engine_data_schema(type_header: &str) -> Option<DataTypeSchema> {
    let short = match type_header.strip_prefix("Acacia.Engine.") {
        Some(qualified) => qualified.rsplit('.').next()?,
        None if !type_header.contains('.') => type_header,
        None => return None,
    };
    match short {
        #[cfg(feature = "editor-package-acacia-rendering3d")]
        "LightingBakeProfile" => {
            let profile = acacia_light3d::LightingBakeProfile::default();
            Some(schema(
                type_header,
                "LightingBakeProfile",
                vec![
                    defaulted(
                        "samples",
                        FieldType::U32,
                        toml::Value::Integer(i64::from(profile.samples)),
                    ),
                    defaulted(
                        "bounces",
                        FieldType::U32,
                        toml::Value::Integer(i64::from(profile.bounces)),
                    ),
                    defaulted(
                        "seed",
                        FieldType::U64,
                        toml::Value::Integer(
                            profile.seed.try_into().expect("default seed fits TOML"),
                        ),
                    ),
                    defaulted(
                        "lightmap_texels_per_unit",
                        FieldType::U32,
                        toml::Value::Integer(i64::from(profile.lightmap_texels_per_unit)),
                    ),
                    defaulted(
                        "lightmap_max_size",
                        FieldType::U32,
                        toml::Value::Integer(i64::from(profile.lightmap_max_size)),
                    ),
                    defaulted(
                        "denoise_lightmaps",
                        FieldType::Bool,
                        toml::Value::Boolean(profile.denoise_lightmaps),
                    ),
                ],
            ))
        }
        "RenderTextureAsset" => Some(schema(
            type_header,
            "RenderTextureAsset",
            vec![
                defaulted("width", FieldType::U32, toml::Value::Integer(256)),
                defaulted("height", FieldType::U32, toml::Value::Integer(256)),
                defaulted("format", FieldType::U32, toml::Value::Integer(0)),
            ],
        )),
        "AcaciaRendererAsset3D" => Some(renderer_schema(
            type_header,
            "AcaciaRendererAsset3D",
            // A new renderer draws deferred, as a project without one does:
            // the managed `AcaciaRendererPath.Deferred`.
            vec![defaulted(
                "rendering_path",
                FieldType::I32,
                toml::Value::Integer(2),
            )],
        )),
        "AcaciaRendererAsset2D" => Some(renderer_schema(
            type_header,
            "AcaciaRendererAsset2D",
            vec![defaulted(
                "isometric_angle",
                FieldType::F32,
                toml::Value::Float(45.0),
            )],
        )),
        "AcaciaShadowFeature" => Some(feature_schema(
            type_header,
            "AcaciaShadowFeature",
            vec![
                defaulted("atlas_size", FieldType::I32, toml::Value::Integer(2048)),
                defaulted("cascade_count", FieldType::I32, toml::Value::Integer(4)),
                defaulted("max_distance", FieldType::F32, toml::Value::Float(100.0)),
                defaulted("depth_bias", FieldType::F32, toml::Value::Float(0.005)),
                defaulted("slope_bias", FieldType::F32, toml::Value::Float(1.5)),
                defaulted("normal_bias", FieldType::F32, toml::Value::Float(0.02)),
                defaulted("filter", FieldType::I32, toml::Value::Integer(1)),
                defaulted(
                    "cascade_split_lambda",
                    FieldType::F32,
                    toml::Value::Float(0.5),
                ),
                defaulted("quality", FieldType::I32, toml::Value::Integer(1)),
            ],
        )),
        "AcaciaLightClustersFeature" => Some(feature_schema(
            type_header,
            "AcaciaLightClustersFeature",
            vec![
                defaulted("tile_size", FieldType::I32, toml::Value::Integer(16)),
                defaulted("cluster_count_z", FieldType::I32, toml::Value::Integer(24)),
                defaulted(
                    "max_lights_per_cluster",
                    FieldType::I32,
                    toml::Value::Integer(64),
                ),
            ],
        )),
        "AcaciaVolumetricFeature" => Some(feature_schema(
            type_header,
            "AcaciaVolumetricFeature",
            vec![
                defaulted("grid_width", FieldType::I32, toml::Value::Integer(160)),
                defaulted("grid_height", FieldType::I32, toml::Value::Integer(90)),
                defaulted("depth_slices", FieldType::I32, toml::Value::Integer(64)),
            ],
        )),
        "AcaciaContactShadowFeature" => Some(feature_schema(
            type_header,
            "AcaciaContactShadowFeature",
            vec![
                defaulted("length", FieldType::F32, toml::Value::Float(0.5)),
                defaulted("max_distance", FieldType::F32, toml::Value::Float(50.0)),
                defaulted("steps", FieldType::I32, toml::Value::Integer(16)),
                defaulted("thickness", FieldType::F32, toml::Value::Float(0.1)),
                defaulted(
                    "half_resolution",
                    FieldType::Bool,
                    toml::Value::Boolean(true),
                ),
            ],
        )),
        "AcaciaSubsurfaceFeature" => Some(feature_schema(
            type_header,
            "AcaciaSubsurfaceFeature",
            vec![],
        )),
        "AcaciaSsaoFeature" => Some(feature_schema(
            type_header,
            "AcaciaSsaoFeature",
            vec![
                defaulted("radius", FieldType::F32, toml::Value::Float(0.5)),
                defaulted("bias", FieldType::F32, toml::Value::Float(0.025)),
                defaulted("sample_count", FieldType::I32, toml::Value::Integer(32)),
            ],
        )),
        "AcaciaDepthOfFieldFeature" => Some(feature_schema(
            type_header,
            "AcaciaDepthOfFieldFeature",
            vec![defaulted(
                "max_blur_radius",
                FieldType::F32,
                toml::Value::Float(0.015),
            )],
        )),
        "AcaciaMotionBlurFeature" => Some(feature_schema(
            type_header,
            "AcaciaMotionBlurFeature",
            vec![
                defaulted("amount", FieldType::F32, toml::Value::Float(0.5)),
                defaulted("max_blur_radius", FieldType::F32, toml::Value::Float(0.05)),
                defaulted("sample_count", FieldType::I32, toml::Value::Integer(16)),
            ],
        )),
        "AcaciaTemporalAntiAliasingFeature" => Some(feature_schema(
            type_header,
            "AcaciaTemporalAntiAliasingFeature",
            vec![
                defaulted("quality", FieldType::I32, toml::Value::Integer(1)),
                defaulted("sharpness", FieldType::F32, toml::Value::Float(0.0)),
                defaulted(
                    "current_frame_weight",
                    FieldType::F32,
                    toml::Value::Float(0.1),
                ),
                defaulted("anti_flicker", FieldType::F32, toml::Value::Float(0.5)),
            ],
        )),
        "AcaciaBloomFeature" => Some(feature_schema(
            type_header,
            "AcaciaBloomFeature",
            vec![
                defaulted("threshold", FieldType::F32, toml::Value::Float(1.0)),
                defaulted("intensity", FieldType::F32, toml::Value::Float(0.8)),
                defaulted("scatter", FieldType::F32, toml::Value::Float(0.7)),
                defaulted("max_iterations", FieldType::I32, toml::Value::Integer(6)),
            ],
        )),
        "AcaciaColorGradingFeature" => Some(feature_schema(
            type_header,
            "AcaciaColorGradingFeature",
            vec![
                defaulted("mode", FieldType::I32, toml::Value::Integer(1)),
                defaulted("post_exposure", FieldType::F32, toml::Value::Float(0.0)),
                defaulted("contrast", FieldType::F32, toml::Value::Float(1.0)),
                defaulted("saturation", FieldType::F32, toml::Value::Float(1.0)),
                defaulted("temperature", FieldType::F32, toml::Value::Float(0.0)),
                defaulted("tint", FieldType::F32, toml::Value::Float(0.0)),
                field("lut", FieldType::String),
            ],
        )),
        "AcaciaAntiAliasingFeature" => Some(feature_schema(
            type_header,
            "AcaciaAntiAliasingFeature",
            vec![
                defaulted("mode", FieldType::I32, toml::Value::Integer(1)),
                defaulted("quality", FieldType::I32, toml::Value::Integer(2)),
                defaulted("sharpness", FieldType::F32, toml::Value::Float(0.2)),
            ],
        )),
        "AcaciaSkyFeature" => Some(feature_schema(
            type_header,
            "AcaciaSkyFeature",
            vec![
                defaulted("aerial_slices", FieldType::I32, toml::Value::Integer(32)),
                defaulted(
                    "environment_update",
                    FieldType::I32,
                    toml::Value::Integer(0),
                ),
                defaulted("clouds_quality", FieldType::I32, toml::Value::Integer(0)),
            ],
        )),
        "AcaciaTonemapFeature" => Some(feature_schema(
            type_header,
            "AcaciaTonemapFeature",
            vec![defaulted(
                "contrast",
                FieldType::F32,
                toml::Value::Float(1.0),
            )],
        )),
        "AcaciaIndirectDrawFeature" => Some(feature_schema(
            type_header,
            "AcaciaIndirectDrawFeature",
            vec![
                defaulted("max_draws", FieldType::I32, toml::Value::Integer(100000)),
                defaulted("compact_draws", FieldType::Bool, toml::Value::Boolean(true)),
            ],
        )),
        "AcaciaOpaqueFeature"
        | "AcaciaTransparentFeature"
        | "AcaciaGBufferFeature"
        | "AcaciaDepthCopyFeature"
        | "AcaciaDeferredLightingFeature"
        | "AcaciaDecalFeature"
        | "AcaciaSpritesFeature"
        | "AcaciaWorldSpritesFeature"
        | "AcaciaUiOverlayFeature"
        | "AcaciaUiScreenCameraFeature"
        | "AcaciaUiWorldSpaceFeature"
        | "AcaciaCompositeFeature"
        | "AcaciaRendererFeatureAsset"
        | "AcaciaRendererFeatureAsset3D"
        | "AcaciaRendererFeatureAsset2D" => Some(feature_schema(type_header, short, Vec::new())),
        _ => None,
    }
}

fn schema(full_name: &str, name: &str, fields: Vec<DataFieldDescriptor>) -> DataTypeSchema {
    DataTypeSchema {
        full_name: full_name.to_string(),
        name: name.to_string(),
        type_id: 0,
        catalog_id: None,
        fields,
    }
}

fn feature_schema(
    full_name: &str,
    name: &str,
    mut fields: Vec<DataFieldDescriptor>,
) -> DataTypeSchema {
    let mut base = vec![
        defaulted("enabled", FieldType::Bool, toml::Value::Boolean(true)),
        defaulted("order", FieldType::I32, toml::Value::Integer(0)),
    ];
    base.append(&mut fields);
    schema(full_name, name, base)
}

fn renderer_schema(
    full_name: &str,
    name: &str,
    mut fields: Vec<DataFieldDescriptor>,
) -> DataTypeSchema {
    fields.push(field(
        "feature_assets",
        FieldType::Array {
            element: Box::new(asset_ref("AcaciaRendererFeatureAsset")),
        },
    ));
    schema(full_name, name, fields)
}

fn field(key: &str, ty: FieldType) -> DataFieldDescriptor {
    DataFieldDescriptor {
        key: key.to_string(),
        ty,
        default: None,
    }
}

fn defaulted(key: &str, ty: FieldType, default: toml::Value) -> DataFieldDescriptor {
    DataFieldDescriptor {
        default: Some(default),
        ..field(key, ty)
    }
}

fn asset_ref(asset_type: &str) -> FieldType {
    FieldType::AssetRef {
        asset_type: Some(DescriptorRef::new(
            DescriptorKey::new(asset_type).expect("built-in asset descriptor key must be valid"),
        )),
    }
}
