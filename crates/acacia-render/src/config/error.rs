use crate::pipeline::PipelineValidationError;

fn format_validation_errors(errors: &[PipelineValidationError]) -> String {
    errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

/// Errors produced while validating or normalizing an authored render feature's
/// settings table.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum FeatureSettingsError {
    #[error("{authored_type} has unknown setting \"{key}\"")]
    UnknownSetting { authored_type: &'static str, key: String },
    #[error("setting \"lut\" uses unsupported LUT color grading")]
    UnsupportedLutColorGrading,
    #[error("setting \"{key}\" must be an unsigned integer")]
    ExpectedUnsignedInteger { key: &'static str },
    #[error("setting \"{key}\" is outside the u32 range")]
    OutsideU32Range { key: &'static str },
    #[error("setting \"{key}\" must be a number")]
    ExpectedNumber { key: &'static str },
    #[error("setting \"{key}\" must be finite")]
    NonFiniteNumber { key: &'static str },
    #[error("setting \"{key}\" must be between {min} and {max}")]
    OutOfU32Range { key: &'static str, min: u32, max: u32 },
    #[error("setting \"{key}\" has unsupported value {value}")]
    UnsupportedEnumValue { key: &'static str, value: u32 },
    #[error("setting \"{key}\" must be non-negative")]
    NegativeNumber { key: &'static str },
    #[error("setting \"{key}\" must be greater than zero")]
    NonPositiveNumber { key: &'static str },
    #[error("setting \"{key}\" must be between {min} and {max}")]
    OutOfF32Range { key: &'static str, min: f32, max: f32 },
    #[error("setting \"{key}\" must be a boolean")]
    ExpectedBool { key: &'static str },
}

/// Errors produced while decoding, encoding, compiling, validating, or merging
/// authored render pipeline configurations.
#[derive(Debug, thiserror::Error)]
pub enum RenderConfigError {
    #[error("{0}")]
    Binary(#[from] acacia_binary::BinaryError),
    #[error("{0}")]
    Value(#[from] acacia_binary::ValueError),
    #[error("AcaciaRendererAsset is abstract; use AcaciaRenderer3DAsset or AcaciaRenderer2DAsset")]
    AbstractRendererAssetType,
    #[error(
        "unsupported renderer asset type \"{asset_type}\"; expected AcaciaRenderer3DAsset or AcaciaRenderer2DAsset"
    )]
    UnsupportedRendererAssetType { asset_type: String },
    #[error("{before} must be enabled before {after}")]
    FeatureOrderViolation { before: &'static str, after: &'static str },
    #[error("render_target.render_scale must be greater than zero")]
    InvalidRenderScale,
    #[error("render_target.sample_count must be 1, 2, 4, or 8, got {sample_count}")]
    InvalidSampleCount { sample_count: u32 },
    #[error("authored renderer rendering_path {value} names no rendering path")]
    InvalidRenderingPath { value: i64 },
    #[error("renderer rendering_path must be 0, 1, or 2")]
    InvalidCompilerRenderingPath,
    #[error("renderer isometric_angle must be finite and within [0, 90] degrees; got {angle}")]
    InvalidIsometricAngle { angle: f32 },
    #[error("renderer feature asset \"{reference}\" is listed more than once")]
    DuplicateFeatureAsset { reference: String },
    #[error("renderer feature asset \"{reference}\" failed to resolve: {source}")]
    FeatureAssetResolutionFailed {
        reference: String,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("renderer feature asset \"{reference}\" has unknown type \"{authored_type}\"")]
    UnknownFeatureAssetType { reference: String, authored_type: String },
    #[error("renderer feature asset \"{reference}\" of type \"{authored_type}\" cannot be used by {renderer}")]
    IncompatibleFeatureDomain {
        reference: String,
        authored_type: String,
        renderer: &'static str,
    },
    #[error("renderer feature ID \"{feature_id}\" is listed more than once")]
    DuplicateFeatureId { feature_id: &'static str },
    #[error("renderer feature asset \"{reference}\" uses unsupported feature \"{feature_id}\"")]
    UnsupportedFeature {
        reference: String,
        feature_id: &'static str,
    },
    #[error("renderer feature asset \"{reference}\" is invalid: {source}")]
    InvalidFeatureSettings {
        reference: String,
        #[source]
        source: FeatureSettingsError,
    },
    #[error("renderer feature_assets must be an array")]
    InvalidFeatureAssetsField,
    #[error("renderer feature_assets[{index}] must be a string asset reference")]
    InvalidFeatureAssetReference { index: usize },
    #[error("renderer feature_assets[{index}] must not be empty")]
    EmptyFeatureAssetReference { index: usize },
    #[error("renderer field \"{field}\" is only valid on {renderer}")]
    RendererFieldWrongType { field: String, renderer: &'static str },
    #[error("renderer asset has unknown field \"{field}\"")]
    UnknownRendererField { field: String },
    #[error("field \"{key}\" must be a non-empty string")]
    ExpectedNonEmptyStringField { key: &'static str },
    #[error("field \"{key}\" must be a boolean")]
    ExpectedBoolField { key: &'static str },
    #[error("field \"{key}\" must be an integer")]
    ExpectedIntegerField { key: &'static str },
    #[error("field \"{key}\" must be a number")]
    ExpectedNumberField { key: &'static str },
    #[error(
        "authored AcaciaRenderer2DAsset does not match the plugin-assembled baseline; \
         the live pipeline does not host acacia::sprites"
    )]
    MissingSpritesHost,
    #[error("authored renderer references {source}; it cannot be merged into the pipeline")]
    FeatureBuildFailed {
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("render feature \"{id}\" names no render pass event, so a renderer cannot place it")]
    MissingFeatureEvent { id: String },
    #[error("renderer feature asset \"{reference}\" names unknown render pass event \"{name}\"")]
    UnknownRenderPassEvent { reference: String, name: String },
    #[error("render pipeline validation failed after additive merge: {}", format_validation_errors(.errors))]
    PipelineValidationFailed { errors: Vec<PipelineValidationError> },
    #[error(
        "unknown render feature ID: \"{id}\"; no constructor was registered for it by this build's render packages"
    )]
    UnknownFeatureId { id: String },
    #[error("{source}")]
    FeatureConstructorFailed {
        id: String,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("no AcaciaRenderer resource present to merge into")]
    MissingPipeline,
    #[error(
        "no RenderFeatureConstructorRegistry resource present; render packages populate it \
         during their plugin build before an authored pipeline can be applied"
    )]
    MissingConstructorRegistry,
    #[error(
        "\"{id}\" was registered after the renderers were assembled; the renderers draw \
         without it until they are assembled again"
    )]
    RegisteredAfterAssembly { id: String },
    #[error("the baked renderers name more than one default {kind:?} renderer")]
    DuplicateDefaultRenderer { kind: crate::CameraSourceKind },
    #[error("a quality level substitutes renderer {renderer} with {substitute}, a renderer of another camera kind")]
    SubstituteOfAnotherKind {
        renderer: acacia_core::AssetId,
        substitute: acacia_core::AssetId,
    },
    #[error("quality level {level} does not exist; the renderers have {count} quality levels")]
    UnknownQualityLevel { level: usize, count: usize },
    #[error(
        "the {path:?} rendering path cannot draw without render feature \"{feature}\", \
         which the graphics device cannot draw"
    )]
    RequiredFeatureUnsupported {
        feature: &'static str,
        path: crate::RenderingPath,
    },
}
