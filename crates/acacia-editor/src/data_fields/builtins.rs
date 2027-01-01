//! Built-in first-party data schemas that are not harvested from project code.

use acacia_api_desc::{DescriptorKey, DescriptorRef, DescriptorValue, FieldType};

use super::{DataFieldDescriptor, DataTypeSchema};

/// The catalog key of the engine's render texture asset, the `type` header of
/// its `.acaciadata` files.
pub(crate) const RENDER_TEXTURE_TYPE_NAME: &str = "acacia.render.rendertexture";

/// The engine's data types that no package describes to the editor: the `type`
/// header of their `.acaciadata` files, and the C# class they are shown by.
const ENGINE_DATA_TYPES: &[(&str, &str)] = &[
    ("acacia.app.collisionsettings", "CollisionSettingsAsset"),
    ("acacia.app.playersettings", "PlayerSettingsAsset"),
    ("acacia.app.renderlayersettings", "RenderLayerSettingsAsset"),
    ("acacia.app.tagsettings", "TagSettingsAsset"),
    ("acacia.audio.audiomixersettings", "AudioMixerSettingsAsset"),
    ("acacia.input.inputactionmap", "InputActionMapAsset"),
    ("acacia.input.inputdevicelayout", "InputDeviceLayoutAsset"),
    ("acacia.input.inputsettings", "InputSettingsAsset"),
    ("acacia.physics2d.physicssettings2d", "PhysicsSettings2DAsset"),
    ("acacia.physics3d.physicssettings3d", "PhysicsSettings3DAsset"),
    ("acacia.post.antialiasingfeature", "AcaciaAntiAliasingFeatureAsset"),
    ("acacia.post.bloomfeature", "AcaciaBloomFeatureAsset"),
    ("acacia.post.colorgradingfeature", "AcaciaColorGradingFeatureAsset"),
    ("acacia.post.compositefeature", "AcaciaCompositeFeatureAsset"),
    ("acacia.post.tonemapfeature", "AcaciaTonemapFeatureAsset"),
    ("acacia.render.renderer2d", "AcaciaRenderer2DAsset"),
    ("acacia.render.renderer3d", "AcaciaRenderer3DAsset"),
    ("acacia.render.renderpipeline", "AcaciaRenderPipelineAsset"),
    ("acacia.render.sortlayersettings", "SortLayerSettingsAsset"),
    ("acacia.render2d.spritesfeature", "AcaciaSpritesFeatureAsset"),
    ("acacia.render2d.worldspritesfeature", "AcaciaWorldSpritesFeatureAsset"),
    (
        "acacia.render3d.contactshadowfeature",
        "AcaciaContactShadowFeatureAsset",
    ),
    ("acacia.render3d.decalfeature", "AcaciaDecalFeatureAsset"),
    (
        "acacia.render3d.deferredlightingfeature",
        "AcaciaDeferredLightingFeatureAsset",
    ),
    ("acacia.render3d.depthcopyfeature", "AcaciaDepthCopyFeatureAsset"),
    ("acacia.render3d.depthoffieldfeature", "AcaciaDepthOfFieldFeatureAsset"),
    ("acacia.render3d.gbufferfeature", "AcaciaGBufferFeatureAsset"),
    ("acacia.render3d.indirectdrawfeature", "AcaciaIndirectDrawFeatureAsset"),
    (
        "acacia.render3d.lightclustersfeature",
        "AcaciaLightClustersFeatureAsset",
    ),
    ("acacia.render3d.motionblurfeature", "AcaciaMotionBlurFeatureAsset"),
    ("acacia.render3d.opaquefeature", "AcaciaOpaqueFeatureAsset"),
    ("acacia.render3d.shadowfeature", "AcaciaShadowFeatureAsset"),
    ("acacia.render3d.skyfeature", "AcaciaSkyFeatureAsset"),
    ("acacia.render3d.ssaofeature", "AcaciaSsaoFeatureAsset"),
    ("acacia.render3d.subsurfacefeature", "AcaciaSubsurfaceFeatureAsset"),
    (
        "acacia.render3d.temporalantialiasingfeature",
        "AcaciaTemporalAntiAliasingFeatureAsset",
    ),
    ("acacia.render3d.transparentfeature", "AcaciaTransparentFeatureAsset"),
    ("acacia.render3d.volumetricfeature", "AcaciaVolumetricFeatureAsset"),
    ("acacia.uipaint.uioverlayfeature", "AcaciaUIOverlayFeatureAsset"),
    (
        "acacia.uipaint.uiscreencamerafeature",
        "AcaciaUIScreenCameraFeatureAsset",
    ),
    ("acacia.uipaint.uiworldspacefeature", "AcaciaUIWorldSpaceFeatureAsset"),
];

fn engine_data_class(type_header: &str) -> Option<&'static str> {
    ENGINE_DATA_TYPES
        .iter()
        .find(|(header, _)| *header == type_header)
        .map(|(_, class)| *class)
}

/// Whether `type_header` heads one of the engine's own data types, which no
/// package's editor authors as an asset.
pub(crate) fn is_engine_data_header(type_header: &str) -> bool {
    engine_data_class(type_header).is_some()
}

/// The name the editor shows for the data type `type_name` heads files with.
/// A project type is written under the name it is shown by; an engine type is
/// written under a catalog key and has a readable name here.
pub fn data_type_label(type_name: &str) -> &str {
    if type_name == RENDER_TEXTURE_TYPE_NAME {
        return "Render Texture";
    }
    engine_data_class(type_name)
        .or_else(|| crate::package::builtin_data_schema(type_name).map(|provider| provider.name))
        .unwrap_or(type_name)
}

/// Resolve an engine-owned data schema.
///
/// Built-ins are intentionally not merged into
/// [`super::DataAssetManifest::type_names`], so engine internals do not appear
/// in the project's "New Data Asset" menu.
pub fn builtin_engine_data_schema(type_header: &str) -> Option<DataTypeSchema> {
    if type_header == RENDER_TEXTURE_TYPE_NAME {
        return Some(schema(
            type_header,
            "RenderTextureAsset",
            vec![
                defaulted("width", FieldType::U32, toml::Value::Integer(256)),
                defaulted("height", FieldType::U32, toml::Value::Integer(256)),
                defaulted("format", FieldType::U32, toml::Value::Integer(0)),
            ],
        ));
    }
    let Some(class) = engine_data_class(type_header) else {
        return crate::package::builtin_data_schema(type_header)
            .map(|provider| schema(type_header, provider.name, (provider.fields)()));
    };
    match class {
        "AcaciaRenderer3DAsset" => Some(renderer_schema(
            type_header,
            "AcaciaRenderer3DAsset",
            // A new renderer draws deferred, as a project without one does:
            // the managed `RenderingPath.Deferred`.
            vec![defaulted("rendering_path", FieldType::I32, toml::Value::Integer(2))],
        )),
        "AcaciaRenderer2DAsset" => Some(renderer_schema(
            type_header,
            "AcaciaRenderer2DAsset",
            vec![
                defaulted("isometric_angle", FieldType::F32, toml::Value::Float(45.0)),
                defaulted("pixels_per_unit", FieldType::F32, toml::Value::Float(100.0)),
                defaulted(
                    "pixel_snap_mode",
                    enum_i32(&["None", "Transform", "Vertex"]),
                    toml::Value::Integer(0),
                ),
                defaulted(
                    "upscale_filter",
                    enum_i32(&["Nearest", "SharpBilinear", "Linear"]),
                    toml::Value::Integer(0),
                ),
            ],
        )),
        "AcaciaShadowFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaShadowFeatureAsset",
            vec![
                defaulted("atlas_size", FieldType::I32, toml::Value::Integer(2048)),
                defaulted("cascade_count", FieldType::I32, toml::Value::Integer(4)),
                defaulted("max_distance", FieldType::F32, toml::Value::Float(100.0)),
                defaulted("depth_bias", FieldType::F32, toml::Value::Float(0.005)),
                defaulted("slope_bias", FieldType::F32, toml::Value::Float(1.5)),
                defaulted("normal_bias", FieldType::F32, toml::Value::Float(0.02)),
                defaulted("filter", FieldType::I32, toml::Value::Integer(1)),
                defaulted("cascade_split_lambda", FieldType::F32, toml::Value::Float(0.5)),
                defaulted("quality", FieldType::I32, toml::Value::Integer(1)),
            ],
        )),
        "AcaciaLightClustersFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaLightClustersFeatureAsset",
            vec![
                defaulted("tile_size", FieldType::I32, toml::Value::Integer(16)),
                defaulted("cluster_count_z", FieldType::I32, toml::Value::Integer(24)),
                defaulted("max_lights_per_cluster", FieldType::I32, toml::Value::Integer(64)),
            ],
        )),
        "AcaciaVolumetricFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaVolumetricFeatureAsset",
            vec![
                defaulted("grid_width", FieldType::I32, toml::Value::Integer(160)),
                defaulted("grid_height", FieldType::I32, toml::Value::Integer(90)),
                defaulted("depth_slices", FieldType::I32, toml::Value::Integer(64)),
            ],
        )),
        "AcaciaContactShadowFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaContactShadowFeatureAsset",
            vec![
                defaulted("length", FieldType::F32, toml::Value::Float(0.5)),
                defaulted("max_distance", FieldType::F32, toml::Value::Float(50.0)),
                defaulted("steps", FieldType::I32, toml::Value::Integer(16)),
                defaulted("thickness", FieldType::F32, toml::Value::Float(0.1)),
                defaulted("half_resolution", FieldType::Bool, toml::Value::Boolean(true)),
            ],
        )),
        "AcaciaSubsurfaceFeatureAsset" => Some(feature_schema(type_header, "AcaciaSubsurfaceFeatureAsset", vec![])),
        "AcaciaSsaoFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaSsaoFeatureAsset",
            vec![
                defaulted("radius", FieldType::F32, toml::Value::Float(0.5)),
                defaulted("bias", FieldType::F32, toml::Value::Float(0.025)),
                defaulted("sample_count", FieldType::I32, toml::Value::Integer(32)),
            ],
        )),
        "AcaciaDepthOfFieldFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaDepthOfFieldFeatureAsset",
            vec![defaulted("max_blur_radius", FieldType::F32, toml::Value::Float(0.015))],
        )),
        "AcaciaMotionBlurFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaMotionBlurFeatureAsset",
            vec![
                defaulted("amount", FieldType::F32, toml::Value::Float(0.5)),
                defaulted("max_blur_radius", FieldType::F32, toml::Value::Float(0.05)),
                defaulted("sample_count", FieldType::I32, toml::Value::Integer(16)),
            ],
        )),
        "AcaciaTemporalAntiAliasingFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaTemporalAntiAliasingFeatureAsset",
            vec![
                defaulted("quality", FieldType::I32, toml::Value::Integer(1)),
                defaulted("sharpness", FieldType::F32, toml::Value::Float(0.0)),
                defaulted("current_frame_weight", FieldType::F32, toml::Value::Float(0.1)),
                defaulted("anti_flicker", FieldType::F32, toml::Value::Float(0.5)),
            ],
        )),
        "AcaciaBloomFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaBloomFeatureAsset",
            vec![
                defaulted("threshold", FieldType::F32, toml::Value::Float(1.0)),
                defaulted("intensity", FieldType::F32, toml::Value::Float(0.8)),
                defaulted("scatter", FieldType::F32, toml::Value::Float(0.7)),
                defaulted("max_iterations", FieldType::I32, toml::Value::Integer(6)),
            ],
        )),
        "AcaciaColorGradingFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaColorGradingFeatureAsset",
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
        "AcaciaAntiAliasingFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaAntiAliasingFeatureAsset",
            vec![
                defaulted("mode", FieldType::I32, toml::Value::Integer(1)),
                defaulted("quality", FieldType::I32, toml::Value::Integer(2)),
                defaulted("sharpness", FieldType::F32, toml::Value::Float(0.2)),
            ],
        )),
        "AcaciaSkyFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaSkyFeatureAsset",
            vec![
                defaulted("aerial_slices", FieldType::I32, toml::Value::Integer(32)),
                defaulted("environment_update", FieldType::I32, toml::Value::Integer(0)),
                defaulted("clouds_quality", FieldType::I32, toml::Value::Integer(0)),
            ],
        )),
        "AcaciaTonemapFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaTonemapFeatureAsset",
            vec![defaulted("contrast", FieldType::F32, toml::Value::Float(1.0))],
        )),
        "AcaciaIndirectDrawFeatureAsset" => Some(feature_schema(
            type_header,
            "AcaciaIndirectDrawFeatureAsset",
            vec![
                defaulted("max_draws", FieldType::I32, toml::Value::Integer(100000)),
                defaulted("compact_draws", FieldType::Bool, toml::Value::Boolean(true)),
            ],
        )),
        "AcaciaOpaqueFeatureAsset"
        | "AcaciaTransparentFeatureAsset"
        | "AcaciaGBufferFeatureAsset"
        | "AcaciaDepthCopyFeatureAsset"
        | "AcaciaDeferredLightingFeatureAsset"
        | "AcaciaDecalFeatureAsset"
        | "AcaciaSpritesFeatureAsset"
        | "AcaciaWorldSpritesFeatureAsset"
        | "AcaciaUIOverlayFeatureAsset"
        | "AcaciaUIScreenCameraFeatureAsset"
        | "AcaciaUIWorldSpaceFeatureAsset"
        | "AcaciaCompositeFeatureAsset" => Some(feature_schema(type_header, class, Vec::new())),
        _ => None,
    }
}

fn schema(full_name: &str, name: &str, fields: Vec<DataFieldDescriptor>) -> DataTypeSchema {
    DataTypeSchema {
        full_name: full_name.to_string(),
        name: name.to_string(),
        type_id: 0,
        fields,
    }
}

fn feature_schema(full_name: &str, name: &str, mut fields: Vec<DataFieldDescriptor>) -> DataTypeSchema {
    let mut base = vec![defaulted("enabled", FieldType::Bool, toml::Value::Boolean(true))];
    base.append(&mut fields);
    schema(full_name, name, base)
}

fn renderer_schema(full_name: &str, name: &str, mut fields: Vec<DataFieldDescriptor>) -> DataTypeSchema {
    fields.push(field(
        "feature_assets",
        FieldType::Array {
            element: Box::new(asset_ref("AcaciaRenderFeatureAsset")),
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

fn enum_i32(members: &[&str]) -> FieldType {
    FieldType::Enum {
        variants: members.iter().map(|member| (*member).to_string()).collect(),
        values: (0..members.len())
            .map(|index| DescriptorValue::new(index as i64))
            .collect(),
    }
}

fn asset_ref(asset_type: &str) -> FieldType {
    FieldType::AssetRef {
        asset_type: Some(DescriptorRef::new(
            DescriptorKey::new(asset_type).expect("built-in asset descriptor key must be valid"),
        )),
    }
}
