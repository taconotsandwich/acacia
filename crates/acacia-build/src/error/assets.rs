use std::path::PathBuf;

use acacia_asset::AssetRegistryError;
use acacia_node::NodeError;
use acacia_pkg::asset_merge::CrossBoundaryViolation;
use acacia_script_fields::ScriptReferenceRegistryError;

/// Why an imported output failed to decode during stale-output verification.
#[derive(Debug, thiserror::Error)]
pub enum StaleOutputDecodeError {
    #[cfg(feature = "acacia-ui")]
    #[error(transparent)]
    UIDocument(#[from] acacia_ui_core::CompiledUIDocumentError),
    #[error(transparent)]
    Binary(#[from] acacia_binary::BinaryError),
    #[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
    #[error(transparent)]
    ParticleEffect(#[from] acacia_vfx::EffectDecodeError),
}

/// Asset merging, node packing, script metadata, startup world, content image, and DLC catalog failures.
#[derive(Debug, thiserror::Error)]
pub enum AssetBuildError {
    #[error("package '{package}' declares asset or world exports but has no assets.registry entries")]
    PackageExportsWithoutRegistry { package: String },

    #[error("failed to parse {}: {source}", path.display())]
    ParseNodeFile {
        path: PathBuf,
        #[source]
        source: NodeError,
    },

    #[error(
        "package '{package}' has {} cross-boundary asset reference violation(s):\n{}",
        violations.len(),
        format_cross_boundary_violations(violations)
    )]
    CrossBoundaryAssetReferences {
        package: String,
        violations: Vec<CrossBoundaryViolation>,
    },

    #[error("failed to serialize merged registry: {0}")]
    SerializeMergedRegistry(#[source] AssetRegistryError),

    #[error("compiled script metadata conflicts with another selected script host: {0}")]
    CompiledScriptMetadataConflict(#[source] ScriptReferenceRegistryError),

    #[error("failed to expand {}: {source}", path.display())]
    ExpandNodeFile {
        path: PathBuf,
        #[source]
        source: NodeError,
    },

    #[error("failed to resolve authored script fields in {}: {source}", path.display())]
    ResolveScriptFields {
        path: PathBuf,
        #[source]
        source: NodeError,
    },

    #[error("failed to canonicalize components in {}: {}", path.display(), issues.join("; "))]
    CanonicalizeComponents { path: PathBuf, issues: Vec<String> },

    #[error("unpackable components in {}: {}", path.display(), issues.join("; "))]
    UnpackableComponents { path: PathBuf, issues: Vec<String> },

    #[error("invalid component data in {}: {}", path.display(), issues.join("; "))]
    InvalidComponentData { path: PathBuf, issues: Vec<String> },

    #[error("failed to pack {}: {source}", path.display())]
    PackNodeFile {
        path: PathBuf,
        #[source]
        source: NodeError,
    },

    #[error("failed to read asset references in {}: {source}", path.display())]
    ReadNodeAssetReferences {
        path: PathBuf,
        #[source]
        source: NodeError,
    },

    #[error(
        "unresolved asset references in {}:\n  - {}\n\
         every referenced id must name an entry in assets.registry; re-importing a \
         source mints a new root asset id, so re-point the field or restore the id",
        path.display(),
        unresolved.join("\n  - ")
    )]
    UnresolvedAssetReferences { path: PathBuf, unresolved: Vec<String> },

    #[error(
        "stale compiled script metadata exists in {} but the project has no C# entry assembly",
        output_dir.display()
    )]
    StaleCompiledScriptMetadata { output_dir: PathBuf },

    #[error("invalid compiled script metadata: {0}")]
    InvalidCompiledScriptMetadata(#[source] std::io::Error),

    #[error("startup_world must not be empty")]
    EmptyStartupWorld,

    #[error("startup_world must be project-relative")]
    AbsoluteStartupWorld { path: PathBuf },

    #[error("startup_world must point to a .acacia node file")]
    StartupWorldNotAcacia { path: PathBuf },

    #[error("startup_world must stay inside the project")]
    StartupWorldOutsideProject { path: PathBuf },

    #[error("startup_world must be under assets/")]
    StartupWorldOutsideAssets { path: PathBuf },

    #[error("startup_world must point to a .acacia file under assets/")]
    StartupWorldMissingFileName { path: PathBuf },

    #[error("node file {} is outside assets/", path.display())]
    NodeFileOutsideAssets { path: PathBuf },

    #[error(
        "the imported output of '{path}' does not decode: {source}; its import cache was cleared and it was \
         imported again from source, which failed too; first attempt: {first_attempt}"
    )]
    UndecodableOutputAfterReimport {
        path: String,
        #[source]
        source: StaleOutputDecodeError,
        first_attempt: String,
    },

    #[error(
        "[build.features] node_references = false, but '{}' packs serialized \
         reference tables; remove the setting to let the build derive it, or \
         clear the references from the world",
        world.display()
    )]
    NodeReferencesDisabledButPresent { world: PathBuf },

    #[error(
        "engine package `{package}` requires build tool features `{}`, which are not compiled into this build tool",
        features.join(", ")
    )]
    UncompiledEnginePackage { package: String, features: Vec<String> },

    #[error("content image entry {} is outside {}: {source}", path.display(), data_dir.display())]
    ContentImageEntryOutsideDataDir {
        path: PathBuf,
        data_dir: PathBuf,
        #[source]
        source: std::path::StripPrefixError,
    },

    #[error("content image entry path is not UTF-8: {path:?}")]
    NonUtf8ContentImageEntryPath { path: PathBuf },

    #[error("failed to parse catalog {}: {source}", path.display())]
    ParseTomlCatalog {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    #[error("unsupported catalog format for {}: expected .toml or .bin", path.display())]
    UnsupportedCatalogFormat { path: PathBuf },

    #[error(
        "failed to load import store: {source}{}",
        if *write_fence_busy {
            ". If this project is open in the editor, use its Build panel or \
             close the editor before building from the CLI."
        } else {
            ""
        }
    )]
    ImportStore {
        #[source]
        source: AssetRegistryError,
        write_fence_busy: bool,
    },
}

fn format_cross_boundary_violations(violations: &[CrossBoundaryViolation]) -> String {
    let mut out = String::new();
    for violation in violations {
        out.push_str(&format!("  - {violation}\n"));
    }
    out
}
