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
            vec![field("isometric_angle", FieldType::F32)],
        )),
        "AcaciaShadowFeature" => Some(feature_schema(
            type_header,
            "AcaciaShadowFeature",
            vec![
                field("atlas_size", FieldType::I32),
                field("cascade_count", FieldType::I32),
                field("max_distance", FieldType::F32),
                field("depth_bias", FieldType::F32),
                field("slope_bias", FieldType::F32),
                field("normal_bias", FieldType::F32),
                field("filter_radius", FieldType::I32),
                field("cascade_split_lambda", FieldType::F32),
                field("quality", FieldType::I32),
            ],
        )),
        "AcaciaForwardPlusLightingFeature" => Some(feature_schema(
            type_header,
            "AcaciaForwardPlusLightingFeature",
            vec![
                field("tile_size", FieldType::I32),
                field("cluster_count_z", FieldType::I32),
                field("max_lights_per_cluster", FieldType::I32),
            ],
        )),
        "AcaciaSsaoFeature" => Some(feature_schema(
            type_header,
            "AcaciaSsaoFeature",
            vec![
                field("radius", FieldType::F32),
                field("bias", FieldType::F32),
                field("sample_count", FieldType::I32),
            ],
        )),
        "AcaciaBloomFeature" => Some(feature_schema(
            type_header,
            "AcaciaBloomFeature",
            vec![
                field("threshold", FieldType::F32),
                field("intensity", FieldType::F32),
                field("scatter", FieldType::F32),
                field("max_iterations", FieldType::I32),
            ],
        )),
        "AcaciaColorGradingFeature" => Some(feature_schema(
            type_header,
            "AcaciaColorGradingFeature",
            vec![
                field("mode", FieldType::I32),
                field("post_exposure", FieldType::F32),
                field("contrast", FieldType::F32),
                field("saturation", FieldType::F32),
                field("temperature", FieldType::F32),
                field("tint", FieldType::F32),
                field("lut", FieldType::String),
            ],
        )),
        "AcaciaAntiAliasingFeature" => Some(feature_schema(
            type_header,
            "AcaciaAntiAliasingFeature",
            vec![
                field("mode", FieldType::I32),
                field("quality", FieldType::I32),
                field("sharpness", FieldType::F32),
            ],
        )),
        "AcaciaSkyboxFeature" => Some(feature_schema(
            type_header,
            "AcaciaSkyboxFeature",
            vec![
                field("face_px", FieldType::String),
                field("face_nx", FieldType::String),
                field("face_py", FieldType::String),
                field("face_ny", FieldType::String),
                field("face_pz", FieldType::String),
                field("face_nz", FieldType::String),
                field("intensity", FieldType::F32),
            ],
        )),
        "AcaciaTonemapFeature" => Some(feature_schema(
            type_header,
            "AcaciaTonemapFeature",
            vec![
                field("exposure", FieldType::F32),
                field("contrast", FieldType::F32),
            ],
        )),
        "AcaciaIndirectDrawFeature" => Some(feature_schema(
            type_header,
            "AcaciaIndirectDrawFeature",
            vec![
                field("max_draws", FieldType::I32),
                field("compact_draws", FieldType::Bool),
            ],
        )),
        "AcaciaOpaqueFeature"
        | "AcaciaTransparentFeature"
        | "AcaciaGBufferFeature"
        | "AcaciaDepthCopyFeature"
        | "AcaciaDeferredLightingFeature"
        | "AcaciaDecalFeature"
        | "AcaciaRenderFeature2D"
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
        field("enabled", FieldType::Bool),
        field("order", FieldType::I32),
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
