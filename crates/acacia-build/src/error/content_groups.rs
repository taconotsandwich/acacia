use std::path::PathBuf;

use acacia_asset::{AssetKey, AssetRegistryError};
use acacia_core::AssetId;
use acacia_loader::AssetError;
use acacia_node::NodeError;

/// Content group packing, staging, UI/input/particle asset validation, and import output lookup failures.
#[derive(Debug, thiserror::Error)]
pub enum ContentGroupBuildError {
    #[error(
        "content group '{group}' has invalid compression '{compression}'; \
         expected 'lz4', 'zstd', 'none', or empty for the default"
    )]
    InvalidCompression { group: String, compression: String },

    #[error(
        "content group '{group}' ends with '{suffix}', which is reserved: \
         a group that compresses writes the assets it cannot shrink -- video containers -- to a sibling of \
         that name. Rename the group"
    )]
    ReservedGroupSuffix { group: String, suffix: &'static str },

    #[error(
        "content group '{group}' references asset {asset_id} but the import manifest has no output for target \
         '{target}'"
    )]
    MissingImportOutput {
        group: String,
        asset_id: AssetId,
        target: String,
    },

    #[error(
        "content group '{group}' references asset {asset_id} but the project import store registry has no \
         matching entry"
    )]
    MissingRegistryEntry { group: String, asset_id: AssetId },

    #[error("asset {asset_id} is too large for an asset group catalog entry")]
    AssetTooLargeForCatalog { asset_id: AssetId },

    #[error("failed to serialize catalog staging: {0}")]
    SerializeCatalogStaging(#[source] toml::ser::Error),

    #[error("failed to parse catalog staging: {0}")]
    ParseCatalogStaging(#[source] toml::de::Error),

    #[error("catalog staging: unsupported version {actual}; expected {expected}")]
    UnsupportedCatalogStagingSchema { actual: u32, expected: u32 },

    #[error(
        "asset {asset_id} ('{key}') depends on asset {dependency}, but {dependency} was not packed into any \
         content group. A dependency may live in a different group, but it must be in the catalog: check that \
         {dependency} is still listed in the project asset registry, that it imported successfully for target \
         '{target}', and that it is not a build-only asset excluded from packing"
    )]
    UnpackedDependency {
        asset_id: AssetId,
        key: String,
        dependency: AssetId,
        target: String,
    },

    #[error(
        "asset '{path}' has type '{type_name}', which only the engine packages {packages:?} load, and the project \
         disables all of them. Add one to [engine.packages] enabled in the project manifest or remove the asset"
    )]
    AssetTypeNeedsPackage {
        path: String,
        type_name: String,
        packages: Vec<String>,
    },

    #[error(
        "asset '{asset}' ({asset_type}) depends on '{dependency}' ({dependency_type}), a type the {role} runtime does \
         not load, so the {role} build leaves it out and the dependency could never resolve. List \
         '{dependency_type}' under the engine package whose loader reads '{asset_type}' in the catalog's \
         asset_types, or stop the importer recording the dependency"
    )]
    RoleExcludedDependency {
        asset: String,
        asset_type: String,
        dependency: String,
        dependency_type: String,
        role: &'static str,
    },

    #[error(
        "the {role} content catalog holds '{key}' of type '{type_name}', which the {role} runtime does not load; \
         the packing step must have left it out"
    )]
    RoleExcludedTypePacked {
        key: String,
        type_name: String,
        role: &'static str,
    },

    #[error("failed to read imported node {asset_path}: {source}")]
    ReadImportedNode {
        asset_path: String,
        #[source]
        source: NodeError,
    },

    #[error("unpackable components in {asset_path}: {}", issues.join("; "))]
    UnpackableImportedNode { asset_path: String, issues: Vec<String> },

    #[error("invalid component data in {asset_path}: {}", issues.join("; "))]
    InvalidImportedNodeComponents { asset_path: String, issues: Vec<String> },

    #[error("read packed content catalog {}: {source}", path.display())]
    ReadPackedCatalog {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("decode packed content catalog {}: {source}", path.display())]
    DecodePackedCatalog {
        path: PathBuf,
        #[source]
        source: AssetError,
    },

    #[error("packed asset {asset_id} references missing content group {group_id}")]
    PackedAssetMissingGroup { asset_id: AssetId, group_id: u32 },

    #[cfg(feature = "acacia-ui")]
    #[error(
        "UI document '{path}' is incompatible with this runtime: {source}. \
         Rebuild acacia-import-worker with this engine checkout and import the project again."
    )]
    IncompatibleUIDocument {
        path: String,
        #[source]
        source: acacia_ui_core::UINodeDocumentError,
    },

    #[cfg(feature = "acacia-ui")]
    #[error("Graph view '{path}' is not a valid UI node document: {source}")]
    InvalidGraphViewDocument {
        path: String,
        #[source]
        source: acacia_ui_core::UINodeDocumentError,
    },

    #[error("{kind} '{path}' needs the acacia-ui engine package, which this build does not compile")]
    UIPackageNotCompiled { kind: &'static str, path: String },

    #[error("Graph view '{path}' has no recorded import output for target '{target}'")]
    GraphViewMissingOutput { path: String, target: String },

    #[error("Graph view '{path}' links non-project stylesheet '{href}'")]
    GraphViewNonProjectStylesheet { path: String, href: String },

    #[error("Graph view '{path}' links stylesheet outside the project: '{href}'")]
    GraphViewStylesheetOutsideProject { path: String, href: String },

    #[error("Graph view '{path}' stylesheet '{href}' must resolve to .css")]
    GraphViewStylesheetNotCss { path: String, href: String },

    #[error("failed to load import target '{target}': missing")]
    MissingImportTarget { target: String },

    #[error("failed to validate import outputs for '{source_key}' in target '{target}': {source}")]
    ValidateImportOutputs {
        source_key: AssetKey,
        target: String,
        #[source]
        source: AssetRegistryError,
    },

    #[error("import outputs for '{source_key}' in target '{target}' failed immutable object validation")]
    InvalidImportOutputs { source_key: AssetKey, target: String },

    #[error("failed to read import output: {0}")]
    ReadImportOutput(#[source] AssetRegistryError),

    #[error("invalid project input settings: {0}")]
    DecodeInputSettings(#[source] acacia_app::settings::SettingsDecodeError),

    #[error("invalid project input settings: {0}")]
    LoadInputSettings(#[source] acacia_app::settings::SettingsError),

    #[cfg(feature = "acacia-input")]
    #[error("invalid project input settings: {0}")]
    InputSettingsConfig(#[source] acacia_input::config::InputConfigError),

    #[error("invalid input asset {path}: {source}")]
    DecodeInputAssetTable {
        path: String,
        #[source]
        source: acacia_app::settings::SettingsDecodeError,
    },

    #[error("invalid input asset {path}: {source}")]
    DecodeInputAssetValue {
        path: String,
        #[source]
        source: acacia_binary::ValueError,
    },

    #[cfg(feature = "acacia-input")]
    #[error("invalid input asset {path}: {source}")]
    InputAssetConfig {
        path: String,
        #[source]
        source: acacia_input::config::InputConfigError,
    },

    #[error("particle effect '{path}' ({asset_id}) failed to decode imported binary output: {source}")]
    DecodeParticleBinary {
        path: String,
        asset_id: AssetId,
        #[source]
        source: acacia_binary::BinaryError,
    },

    #[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
    #[error("particle effect '{path}' ({asset_id}) failed to decode imported binary output: {source}")]
    DecodeParticleEffect {
        path: String,
        asset_id: AssetId,
        #[source]
        source: acacia_vfx::EffectDecodeError,
    },

    #[error(
        "particle effect '{path}' ({asset_id}) needs the acacia-particles2d or acacia-particles3d engine \
         package, which this build does not compile"
    )]
    ParticlesPackageNotCompiled { path: String, asset_id: AssetId },

    #[error("particle effect '{path}' ({asset_id}) is invalid:\n  - {}", errors.join("\n  - "))]
    InvalidParticleEffect {
        path: String,
        asset_id: AssetId,
        errors: Vec<String>,
    },

    #[error("particle systems are invalid:\n  - {}", problems.join("\n  - "))]
    InvalidParticleSystems { problems: Vec<String> },

    #[error("terrain asset '{path}' ({asset_id}) failed to decode imported binary output: {message}")]
    DecodeTerrainData {
        path: String,
        asset_id: AssetId,
        message: String,
    },

    #[error(
        "terrain asset '{terrain_path}' ({terrain_id}) lists tile {tile_id} at coord [{}, {}], \
         but {tile_id} was not packed into any content group",
        coord[0],
        coord[1]
    )]
    TerrainTileNotPacked {
        terrain_path: String,
        terrain_id: AssetId,
        coord: [u32; 2],
        tile_id: AssetId,
    },

    #[error(
        "terrain asset '{terrain_path}' ({terrain_id}) lists tile {tile_id} at coord [{}, {}], \
         which has packed type '{actual}' instead of '{expected}'",
        coord[0],
        coord[1]
    )]
    TerrainTileTypeMismatch {
        terrain_path: String,
        terrain_id: AssetId,
        coord: [u32; 2],
        tile_id: AssetId,
        expected: &'static str,
        actual: String,
    },

    #[error(
        "terrain asset '{terrain_path}' ({terrain_id}) in content group '{terrain_group}' lists tile \
         '{tile_path}' ({tile_id}) at coord [{}, {}] in content group '{tile_group}', which is neither \
         the terrain's own group nor an always_loaded group",
        coord[0],
        coord[1]
    )]
    TerrainTileIncompatibleGroup {
        terrain_path: String,
        terrain_id: AssetId,
        terrain_group: String,
        coord: [u32; 2],
        tile_id: AssetId,
        tile_path: String,
        tile_group: String,
    },
}
