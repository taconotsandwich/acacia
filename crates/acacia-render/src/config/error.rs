use crate::pipeline::PipelineValidationError;

fn format_validation_errors(errors: &[PipelineValidationError]) -> String {
    errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

/// Errors produced while decoding, encoding, compiling, validating, or merging
/// authored render pipeline configurations.
#[derive(Debug, thiserror::Error)]
pub enum RenderConfigError {
    #[error("{0}")]
    Binary(#[from] acacia_binary::BinaryError),
    #[error("{0}")]
    Value(#[from] acacia_binary::ValueError),
    #[error("AcaciaRendererAsset is abstract; use AcaciaRendererAsset3D or AcaciaRendererAsset2D")]
    AbstractRendererAssetType,
    #[error(
        "unsupported renderer asset type \"{asset_type}\"; expected AcaciaRendererAsset3D or AcaciaRendererAsset2D"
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
    #[error("renderer feature asset \"{reference}\" failed to resolve: {detail}")]
    FeatureAssetResolutionFailed { reference: String, detail: String },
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
    #[error("renderer feature asset \"{reference}\" has negative order {order}")]
    NegativeFeatureOrder { reference: String, order: i64 },
    #[error("renderer feature asset \"{reference}\" is invalid: {detail}")]
    InvalidFeatureSettings { reference: String, detail: String },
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
        "authored AcaciaRendererAsset2D does not match the plugin-assembled baseline; \
         the live pipeline does not host acacia::sprites"
    )]
    MissingSpritesHost,
    #[error("authored renderer references {detail}; it cannot be merged into the pipeline")]
    FeatureBuildFailed { detail: String },
    #[error(
        "authored render feature \"{id}\" has no canonical pipeline position and cannot be \
         inserted by the startup merge"
    )]
    NoCanonicalFeaturePosition { id: String },
    #[error("render pipeline validation failed after additive merge: {}", format_validation_errors(.errors))]
    PipelineValidationFailed { errors: Vec<PipelineValidationError> },
    #[error(
        "unknown render feature ID: \"{id}\"; no constructor was registered for it by this build's render packages"
    )]
    UnknownFeatureId { id: String },
    #[error("{detail}")]
    FeatureConstructorFailed { id: String, detail: String },
    #[error("no RenderPipeline resource present to merge into")]
    MissingPipeline,
    #[error(
        "no RenderFeatureConstructorRegistry resource present; render packages populate it \
         during their plugin build before an authored pipeline can be applied"
    )]
    MissingConstructorRegistry,
}
