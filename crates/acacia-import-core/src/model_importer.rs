use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult, ImportStage,
    ImportValidateSettingsRequest, Importer, ImporterMetadata, ImporterSettingsSchema,
};
use acacia_model_import::{
    ModelImportCapabilities, TextureEncoder, analyze_model_dependencies, model_import_settings_schema,
    validate_model_settings,
};

use crate::atex_texture_encoder::AtexTextureEncoder;

/// Format-specific model importer hooks wrapped by [`AtexModelImporter`].
pub trait ModelFormatImporter: Send + Sync + Copy + 'static {
    /// Registered importer id (e.g. `"fbx"`, `"gltf"`, `"obj"`).
    fn id(&self) -> &'static str;

    /// Version string for the current capability configuration.
    fn algorithm_version(&self) -> &'static str;

    /// Owning engine package name.
    fn package(&self) -> &'static str;

    /// Source file extensions handled by this importer.
    fn extensions(&self) -> &'static [&'static str];

    /// Feature/setting capabilities active for this importer configuration.
    fn capabilities(&self) -> ModelImportCapabilities;

    /// Discover all source filesystem dependencies for dirty tracking.
    fn input_files(&self, source: &Path, asset_root: &Path) -> Result<Vec<PathBuf>, AssetRegistryError>;

    /// Execute model import with an injected [`TextureEncoder`].
    fn import_with_encoder(
        &self,
        ctx: &ImportExecuteRequest,
        encoder: &dyn TextureEncoder,
    ) -> Result<ImportResult, AssetRegistryError>;

    /// Whether `analyze` attaches the importer's algorithm version as its action variant.
    fn with_action_variant(&self) -> bool {
        false
    }
}

/// [`Importer`] adapter injecting [`AtexTextureEncoder`] for registered model importers.
#[derive(Debug, Default, Clone, Copy)]
pub struct AtexModelImporter<M>(pub M);

impl<M> AtexModelImporter<M> {
    /// Wrap a [`ModelFormatImporter`] implementation.
    pub const fn new(inner: M) -> Self {
        Self(inner)
    }
}

impl<M: ModelFormatImporter> Importer for AtexModelImporter<M> {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            self.0.id(),
            self.0.algorithm_version(),
            self.0.package(),
            self.0.extensions().iter().copied(),
            ImportStage::Aggregate,
        )
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let encoder = AtexTextureEncoder::from_target(ctx.target());
        self.0.import_with_encoder(ctx, &encoder)
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        model_import_settings_schema(self.0.capabilities())
    }

    fn validate_settings(&self, request: &ImportValidateSettingsRequest) -> Result<(), AssetRegistryError> {
        validate_model_settings(request, self.0.capabilities())
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let analysis = analyze_model_dependencies(
            self.0.algorithm_version(),
            request,
            self.0.capabilities(),
            |source, asset_root| self.0.input_files(source, asset_root),
        )?;
        if self.0.with_action_variant() {
            Ok(analysis.with_action_variant(self.0.algorithm_version())?)
        } else {
            Ok(analysis)
        }
    }
}
