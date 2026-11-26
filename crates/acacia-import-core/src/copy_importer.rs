//! A verbatim source importer with package-contributed typed extensions.

use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};
use acacia_core::Asset;

pub const COPY_IMPORTER_ALGORITHM: &str = "verbatim-typed-fonts-and-stylesheets";

const BUILTIN_EXTENSIONS: &[&str] = &[
    "txt", "json", "toml", "yaml", "cur", "eot", "woff", "woff2", "svg",
];

/// A package-specific extension handled by [`CopyImporter`].
pub struct CopyImporterExtension {
    extension: &'static str,
    type_name: &'static str,
    validate: fn(&Path) -> Result<(), AssetRegistryError>,
}

impl CopyImporterExtension {
    pub const fn new(
        extension: &'static str,
        type_name: &'static str,
        validate: fn(&Path) -> Result<(), AssetRegistryError>,
    ) -> Self {
        Self {
            extension,
            type_name,
            validate,
        }
    }
}

/// Package contributions that tailor a [`CopyImporter`] for one worker.
#[derive(Default)]
pub struct CopyImporterExtensions {
    excluded_builtin_extensions: Vec<&'static str>,
    extensions: Vec<CopyImporterExtension>,
}

impl CopyImporterExtensions {
    pub fn exclude_builtin(&mut self, extension: &'static str) {
        if !self.excluded_builtin_extensions.contains(&extension) {
            self.excluded_builtin_extensions.push(extension);
        }
    }

    pub fn register(&mut self, extension: CopyImporterExtension) {
        assert!(
            !self
                .extensions
                .iter()
                .any(|registered| registered.extension == extension.extension),
            "copy importer extension `{}` registered twice",
            extension.extension,
        );
        self.extensions.push(extension);
    }
}

/// Copies source files verbatim, giving registered extensions their package
/// runtime type after validation.
pub struct CopyImporter {
    extensions: CopyImporterExtensions,
}

impl CopyImporter {
    pub fn new(extensions: CopyImporterExtensions) -> Self {
        Self { extensions }
    }
}

impl Default for CopyImporter {
    fn default() -> Self {
        Self::new(CopyImporterExtensions::default())
    }
}

impl Importer for CopyImporter {
    fn metadata(&self) -> ImporterMetadata {
        let mut extensions = BUILTIN_EXTENSIONS
            .iter()
            .copied()
            .filter(|extension| {
                !self
                    .extensions
                    .excluded_builtin_extensions
                    .iter()
                    .any(|excluded| excluded == extension)
            })
            .collect::<Vec<_>>();
        extensions.extend(
            self.extensions
                .extensions
                .iter()
                .map(|extension| extension.extension),
        );
        ImporterMetadata::new(
            "copy",
            COPY_IMPORTER_ALGORITHM,
            "acacia-core",
            extensions,
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
        Ok(acacia_asset::ImportAnalysis::new(
            self.metadata().algorithm_version,
        )?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());
        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let type_name = match extension.as_str() {
            "txt" | "json" | "toml" | "yaml" => acacia_loader::Text::TYPE_NAME.to_string(),
            _ => self
                .extensions
                .extensions
                .iter()
                .find(|registered| registered.extension == extension)
                .map(|registered| -> Result<String, AssetRegistryError> {
                    (registered.validate)(source)?;
                    Ok(registered.type_name.to_string())
                })
                .transpose()?
                .unwrap_or_else(|| acacia_loader::Bytes::TYPE_NAME.to_string()),
        };
        Ok(ImportResult::single(
            ctx.asset_id(),
            type_name,
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

#[cfg(test)]
#[path = "tests/copy_importer/mod.rs"]
mod tests;
