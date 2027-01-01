use crate::pipeline::PipelineValidationError;

fn format_validation_errors(errors: &[PipelineValidationError]) -> String {
    errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

/// A feature's or a renderer's settings that its schema, or the feature,
/// refuses.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum FeatureSettingError {
    /// The settings name a field the schema does not have.
    #[error("{schema} has no setting \"{key}\"")]
    UnknownSetting { schema: String, key: String },
    /// A value the field's kind, range or enum domain refuses.
    #[error("setting \"{key}\" of {schema} is invalid: {reason}")]
    InvalidValue {
        schema: String,
        key: String,
        reason: String,
    },
    /// A value the schema allows that the feature cannot use.
    #[error("setting \"{key}\" is not supported: {reason}")]
    UnsupportedValue { key: String, reason: String },
    /// A zone override field that is not one the feature's schema blends.
    #[error("zone override {zone} blends \"{key}\", which {schema} does not blend")]
    UnblendableOverride { zone: String, schema: String, key: String },
}

/// Errors produced while decoding, encoding, compiling, validating, or merging
/// authored render pipeline configurations.
#[derive(Debug, thiserror::Error)]
pub enum RenderConfigError {
    #[error("{0}")]
    Binary(#[from] acacia_binary::BinaryError),
    #[error("{0}")]
    Value(#[from] acacia_binary::ValueError),
    #[error("AcaciaRendererAsset is abstract; use acacia.render.renderer3d or acacia.render.renderer2d")]
    AbstractRendererAssetType,
    #[error(
        "unsupported renderer asset type \"{asset_type}\"; \
         expected acacia.render.renderer3d or acacia.render.renderer2d"
    )]
    UnsupportedRendererAssetType { asset_type: String },
    #[error("render_target.render_scale must be greater than zero")]
    InvalidRenderScale,
    #[error("render_target.sample_count must be 1, 2, 4, or 8, got {sample_count}")]
    InvalidSampleCount { sample_count: u32 },
    #[error("authored renderer rendering_path {value} names no rendering path")]
    InvalidRenderingPath { value: i64 },
    #[error("renderer rendering_path must be 0, 1, or 2")]
    InvalidCompilerRenderingPath,
    #[error("renderer settings are invalid: {source}")]
    InvalidRendererSettings {
        #[source]
        source: FeatureSettingError,
    },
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
    #[error("renderer feature asset \"{reference}\" is invalid: {source}")]
    InvalidFeatureSettings {
        reference: String,
        #[source]
        source: FeatureSettingError,
    },
    #[error("renderer feature_assets must be an array")]
    InvalidFeatureAssetsField,
    #[error("renderer feature_assets[{index}] must be a string asset reference")]
    InvalidFeatureAssetReference { index: usize },
    #[error("renderer feature_assets[{index}] must not be empty")]
    EmptyFeatureAssetReference { index: usize },
    #[error("renderer drawn_pass_tags must be an array")]
    InvalidDrawnPassTagsField,
    #[error("renderer drawn_pass_tags[{index}] must be a string material pass tag")]
    InvalidDrawnPassTag { index: usize },
    #[error("renderer drawn_pass_tags[{index}] must not be empty")]
    EmptyDrawnPassTag { index: usize },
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
        "the authored 2D renderer does not match the plugin-assembled baseline; \
         the live pipeline hosts no feature that serves Camera2D alone"
    )]
    MissingCamera2DHost,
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
    #[error("no renderer found for camera kind {kind:?} and renderer {renderer:?}")]
    RendererNotFound {
        kind: crate::CameraSourceKind,
        renderer: Option<acacia_core::AssetId>,
    },
    #[error("render feature \"{id}\" is not present in the addressed renderer")]
    FeatureNotFound { id: String },
}
