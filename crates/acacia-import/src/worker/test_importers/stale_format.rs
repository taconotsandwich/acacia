use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportProgressSink, ImportResult,
    Importer, ImporterMetadata,
};

use super::{PACKAGE_STALE_FORMAT, source_metadata};

/// An importer whose output format comes from a file outside its action
/// identity, `stale-format` beside the assets folder, the way a compiled data
/// shape changes with the engine while the identity stays.
///
/// `root.fmt` reads the published object of `leaf.fmt` and refuses one in
/// another format; a source holding `broken` fails on its own, and one
/// holding `block` never answers, so its request times out. Each execution
/// appends the source's file name to `stale-format-runs`.
pub(super) struct StaleFormatImporter;

const ROOT: &str = "root.fmt";
const LEAF_REFERENCE: &str = "project://assets/leaf.fmt";

impl Importer for StaleFormatImporter {
    fn metadata(&self) -> ImporterMetadata {
        source_metadata("test-stale-format", PACKAGE_STALE_FORMAT, &["fmt"])
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let analysis = ImportAnalysis::new(self.metadata().algorithm_version)?;
        if file_name(request.source_path())? == ROOT {
            Ok(analysis.with_resolved_asset_references(request, [LEAF_REFERENCE])?)
        } else {
            Ok(analysis)
        }
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let name = file_name(request.source_path())?;
        let project = project_dir(request);
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(project.join("stale-format-runs"))?
            .write_all(format!("{name}\n").as_bytes())?;
        let source = fs::read(request.source_path())?;
        if contains(&source, b"block") {
            loop {
                std::thread::park();
            }
        }
        let format = fs::read_to_string(project.join("stale-format")).unwrap_or_else(|_| "initial".to_string());
        let format = format.trim();
        let mut payload = format!("{format}:").into_bytes();
        payload.extend_from_slice(&source);
        let mut dependencies = Vec::new();
        if name == ROOT {
            let leaf = request
                .resolve_asset_reference(LEAF_REFERENCE)
                .ok_or_else(|| AssetRegistryError::Import("leaf reference did not resolve".to_string()))?;
            let bytes = request.read_asset_dependency(leaf)?;
            if !bytes.starts_with(format!("{format}:").as_bytes()) {
                return Err(AssetRegistryError::Import(format!(
                    "leaf object is not in format {format}"
                )));
            }
            payload.push(b'<');
            payload.extend_from_slice(&bytes);
            dependencies.push(leaf);
        }
        if contains(&source, b"broken") {
            return Err(AssetRegistryError::Import(format!("{name} is broken")));
        }
        let output_path = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output_path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &payload)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "StaleFormatAsset",
            output_path,
            dependencies,
        ))
    }
}

fn contains(source: &[u8], word: &[u8]) -> bool {
    source.windows(word.len()).any(|window| window == word)
}

fn file_name(source_path: &str) -> Result<&str, AssetRegistryError> {
    Path::new(source_path)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AssetRegistryError::Import("test source has no file name".to_string()))
}

fn project_dir(request: &ImportExecuteRequest) -> PathBuf {
    Path::new(request.asset_root())
        .parent()
        .expect("the asset root lies inside the project")
        .to_path_buf()
}
