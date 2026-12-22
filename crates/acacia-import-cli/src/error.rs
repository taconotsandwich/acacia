use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ImportCliError {
    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error(transparent)]
    Import(#[from] acacia_import::ImportFailure),

    #[error(transparent)]
    AssetRegistry(#[from] acacia_asset::AssetRegistryError),

    #[error(transparent)]
    Asset(#[from] acacia_loader::AssetError),

    #[error(transparent)]
    IO(#[from] std::io::Error),

    #[error("the import was canceled")]
    Canceled,

    #[error("'{path}' is not a path under assets/")]
    AssetPathOutsideAssets { path: String },

    #[error("the import of '{path}' published no asset")]
    AssetNotImported { path: String },

    #[error("no assets/ directory under {}", .project.display())]
    MissingAssetsDirectory { project: PathBuf },

    #[error(
        "import-model service project root '{}' does not match the required project root '{}'",
        .service_root.display(),
        .required_root.display()
    )]
    ServiceProjectMismatch {
        service_root: PathBuf,
        required_root: PathBuf,
    },

    #[error("import-model service target {service_target:?} does not match the required target {required_target:?}")]
    ServiceTargetMismatch {
        service_target: acacia_asset::ImportTarget,
        required_target: acacia_asset::ImportTarget,
    },

    #[error("model texture dependency '{reference}' has no registered image importer: {source}")]
    MissingTextureImporter {
        reference: String,
        #[source]
        source: Box<acacia_asset::AssetRegistryError>,
    },

    #[error("model texture dependency '{reference}' is owned by importer '{importer_id}' instead of 'image'")]
    UnexpectedTextureImporter { reference: String, importer_id: String },

    #[error("duplicate model texture reference: {reference}")]
    DuplicateTextureReference { reference: String },

    #[error("failed to author staged asset key '{reference}': {source}")]
    InvalidStagedAssetKey {
        reference: String,
        #[source]
        source: acacia_asset::AssetUriError,
    },

    #[error("staged model path is outside the project asset directory: {}", .path.display())]
    StagedPathOutsideAssets { path: PathBuf },

    #[error("staged model path is not UTF-8: {}", .path.display())]
    StagedPathNotUtf8 { path: PathBuf },

    #[error(
        "staged model path contains a backslash, which is not canonical on this platform: {}",
        .path.display()
    )]
    StagedPathBackslash { path: PathBuf },

    #[error("staged model path is outside the project directory: {}", .path.display())]
    StagedPathOutsideProject { path: PathBuf },

    #[error("staged model path must not be a symlink: {}", .path.display())]
    StagedPathSymlink { path: PathBuf },

    #[error("staged model path must not traverse a symlink: {}", .path.display())]
    StagedPathTraversesSymlink { path: PathBuf },

    #[error("model source does not exist: {}", .path.display())]
    ModelSourceNotFound { path: PathBuf },

    #[error("expected a .fbx, .gltf, .glb, or .obj file: {}", .path.display())]
    UnsupportedModelFormat { path: PathBuf },

    #[error(
        "{} needs the {package} engine package, which this build does not compile",
        .path.display()
    )]
    UncompiledModelFormat { path: PathBuf, package: &'static str },

    #[error("model source has no {component}: {}", .path.display())]
    MissingModelSourceComponent { path: PathBuf, component: &'static str },

    #[error("staged dependency has no parent directory: {}", .path.display())]
    StagedDependencyMissingParent { path: PathBuf },

    #[error("model dependency reference '{reference}' resolves inconsistently")]
    InconsistentDependencyReference { reference: String },

    #[error("model dependency '{reference}' does not exist: {}", .path.display())]
    ModelDependencyNotFound { reference: String, path: PathBuf },

    #[error(
        "model dependency '{reference}' does not match its source-relative path '{}'",
        .relative_path.display()
    )]
    DependencyPathMismatch { reference: String, relative_path: PathBuf },

    #[error(
        "model dependencies '{first}' and '{second}' map to the same staged path: {}",
        .staged_path.display()
    )]
    StagedPathCollision {
        first: String,
        second: String,
        staged_path: PathBuf,
    },

    #[error("model dependency is outside the model source directory: {}", .path.display())]
    DependencyOutsideSourceDirectory { path: PathBuf },

    #[error("model dependency has an empty source-relative path: {}", .path.display())]
    EmptyDependencyPath { path: PathBuf },

    #[error("model dependency reference contains a backslash, which is not canonical on this platform: {reference}")]
    DependencyReferenceBackslash { reference: String },

    #[error("model dependency reference must be relative: {reference}")]
    AbsoluteDependencyReference { reference: String },

    #[error("model dependency reference must stay inside the staged model directory: {reference}")]
    EscapingDependencyReference { reference: String },

    #[error("model dependency reference cannot be empty")]
    EmptyDependencyReference,
}

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;
