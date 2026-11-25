//! `.html` importer.
//!
//! Source format: a UTF-8 HTML document with its inline `<style>` blocks and
//! `<link rel="stylesheet">` references. The import compiles it against the
//! authoring manifest this build selected and writes the compiled document:
//! interned strings, resolved identities, parsed declarations, and the engine
//! packages the document needs. The runtime reads exactly those bytes, so a
//! document that fails to compile never reaches a screen, and every problem is
//! reported here against the line the author wrote. The compiled document
//! names each file it was composed from by its project key, so the bytes are
//! the same from every checkout of the project.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use acacia_asset::{
    AssetKey, AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer,
    ImporterMetadata,
};
use acacia_ui_authoring::ui_authoring_manifest;
use acacia_ui_compiler::{compile_ui_source, source::load_ui_source};
use acacia_ui_core::{COMPILED_UI_DECLARATIONS, CompiledUiDocument};

/// Names the stored declarations, so a change to how any declaration is stored
/// reimports every document compiled before it.
static ALGORITHM_VERSION: LazyLock<String> =
    LazyLock::new(|| algorithm_version(COMPILED_UI_DECLARATIONS));

pub struct UIDocumentImporter;

impl Importer for UIDocumentImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "ui-document",
            ALGORITHM_VERSION.as_str(),
            "acacia-ui",
            ["html"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
        let source = load_ui_source(Path::new(request.source_path()))
            .map_err(|errors| AssetRegistryError::Import(errors.to_string()))?;
        Ok(
            acacia_asset::ImportAnalysis::new(self.metadata().algorithm_version)?
                .with_source_inputs(
                    source
                        .documents()
                        .iter()
                        .skip(1)
                        .map(std::path::PathBuf::from)
                        .collect(),
                )?,
        )
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let mut authored = load_ui_source(Path::new(ctx.source_path()))
            .map_err(|errors| AssetRegistryError::Import(errors.to_string()))?;
        let asset_root = Path::new(ctx.asset_root()).canonicalize()?;
        authored.rename_documents(|path| project_key(&asset_root, Path::new(path)))?;
        let manifest = ui_authoring_manifest().map_err(|error| {
            AssetRegistryError::Import(format!("the authoring manifest does not assemble: {error}"))
        })?;
        let document: CompiledUiDocument =
            compile_ui_source(ctx.source_key().as_str(), &authored, &manifest)
                .map_err(|errors| AssetRegistryError::Import(errors.to_string()))?;

        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, document.to_bytes())?;

        Ok(ImportResult::single(
            ctx.asset_id(),
            "acacia.uicore.compileduidocument",
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

/// The algorithm version for the declarations manifest `declarations`: the
/// first 16 hex characters of its SHA-256.
fn algorithm_version(declarations: &str) -> String {
    let digest = acacia_asset::hash_bytes(declarations.as_bytes());
    format!(
        "source-composition-1/declarations-{}",
        &digest.as_str()[..16]
    )
}

/// The project key of `path`, a canonical file the composition read.
fn project_key(asset_root: &Path, path: &Path) -> Result<String, AssetRegistryError> {
    let relative = path
        .strip_prefix(asset_root)
        .ok()
        .and_then(Path::to_str)
        .ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "UI source `{}` is not a UTF-8 path below asset root `{}`",
                path.display(),
                asset_root.display()
            ))
        })?;
    AssetKey::project(format!("assets/{relative}"))
        .map(|key| key.as_str().to_owned())
        .map_err(|error| AssetRegistryError::InvalidAssetKey(error.to_string()))
}

#[cfg(test)]
#[path = "tests/ui_document_importer/mod.rs"]
mod tests;
