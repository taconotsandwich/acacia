#![forbid(unsafe_code)]

pub mod requests;

use std::path::Path;

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAnalysis, ImportAnalyzeRequest, ImportAssetDependency,
    ImportExecuteRequest, ImportPrimaryInput, ImportSourceInput, Importer, ImporterActionIdentity,
    ImporterImplementation, hash_file,
};

pub fn test_execute_request(
    importer: &dyn Importer,
    request: &ImportAnalyzeRequest,
    analysis: &ImportAnalysis,
    output_dir: &Path,
) -> ImportExecuteRequest {
    let asset_root = Path::new(request.asset_root());
    let source_inputs = analysis
        .source_inputs()
        .iter()
        .map(|path| {
            assert!(
                path.is_absolute(),
                "test source input must be an absolute path"
            );
            let relative = path.strip_prefix(asset_root).unwrap_or_else(|_| {
                panic!(
                    "test source input `{}` must be inside asset root `{}`",
                    path.display(),
                    asset_root.display()
                )
            });
            let key = AssetKey::project(
                Path::new("assets")
                    .join(relative)
                    .to_string_lossy()
                    .replace('\\', "/"),
            )
            .unwrap();
            ImportSourceInput::new(
                key,
                path.exists().then(|| hash_file(path).unwrap()),
                analysis.claimed_sources().contains(path),
            )
            .unwrap()
        })
        .collect();
    let dependencies = analysis
        .asset_dependencies()
        .iter()
        .map(|asset_id| {
            let references = analysis
                .resolved_asset_references()
                .iter()
                .filter_map(|(reference, resolved)| {
                    (resolved == asset_id).then_some(reference.clone())
                })
                .collect();
            ImportAssetDependency::new(*asset_id, None, references).unwrap()
        })
        .collect();
    let metadata = importer.metadata();
    let importer_identity = ImporterActionIdentity::new(
        metadata.id,
        metadata.algorithm_version,
        analysis.action_variant(),
        metadata.package,
        "acacia-test-engine",
        ImporterImplementation::BuiltIn,
    )
    .unwrap();
    let identity = ImportActionIdentity::new(
        ImportPrimaryInput::new(
            request.asset_id(),
            request.source_key().clone(),
            hash_file(Path::new(request.source_path())).unwrap(),
        )
        .unwrap(),
        source_inputs,
        dependencies,
        request.settings().clone(),
        request.target().clone(),
        importer_identity,
    )
    .unwrap();
    ImportExecuteRequest::new(
        identity,
        request.source_path(),
        output_dir.to_string_lossy(),
        request.asset_root(),
    )
    .unwrap()
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
