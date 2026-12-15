use std::{fmt, io, path::PathBuf};

use acacia_dev_support::WorkspaceMetadataError;
use acacia_module_files::ModuleDeclareError;

/// Failure while loading Cargo workspace inventory, manifest target settings,
/// or source feature gates and test modules.
#[derive(Debug)]
pub enum CargoInventoryError {
    WorkspaceMetadata(WorkspaceMetadataError),
    ReadManifest {
        path: PathBuf,
        source: io::Error,
    },
    ParseManifest {
        path: PathBuf,
        source: toml::de::Error,
    },
    InvalidManifest {
        path: PathBuf,
        message: String,
    },
    MissingCustomTestHarness {
        package: String,
        harness: String,
    },
    DuplicateWorkspacePackage {
        package: String,
    },
    ReadSource {
        path: PathBuf,
        source: io::Error,
    },
    ParseSource {
        path: PathBuf,
        source: syn::Error,
    },
    ModuleDeclare {
        path: PathBuf,
        source: ModuleDeclareError,
    },
    ProptestSyntax {
        path: PathBuf,
        scope: String,
        source: syn::Error,
    },
    InvalidPredicateSyntax {
        path: PathBuf,
        scope: String,
        attribute: &'static str,
        operator: String,
        source: syn::Error,
    },
    UndeclaredFeatures {
        path: PathBuf,
        scope: Option<String>,
        features: Vec<String>,
    },
    DuplicateModule {
        path: PathBuf,
        module: String,
    },
    AlwaysFalseCfg {
        path: PathBuf,
        scope: String,
    },
    SourceModel {
        path: PathBuf,
        message: String,
    },
}

impl fmt::Display for CargoInventoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkspaceMetadata(error) => error.fmt(f),
            Self::ReadManifest { path, source } => write!(f, "read {}: {source}", path.display()),
            Self::ParseManifest { path, source } => write!(f, "parse {}: {source}", path.display()),
            Self::InvalidManifest { path, message } => write!(f, "parse {}: {message}", path.display()),
            Self::MissingCustomTestHarness { package, harness } => write!(
                f,
                "{package} declares custom test harness `{harness}` but Cargo metadata omits it"
            ),
            Self::DuplicateWorkspacePackage { package } => {
                write!(f, "Cargo metadata contains duplicate workspace package `{package}`")
            }
            Self::ReadSource { path, source } => write!(f, "read Cargo target source {}: {source}", path.display()),
            Self::ParseSource { path, source } => write!(f, "parse Cargo target source {}: {source}", path.display()),
            Self::ModuleDeclare { path, source } => write!(f, "parse Cargo target source {}: {source}", path.display()),
            Self::ProptestSyntax { path, scope, source } => {
                write!(f, "parse Cargo target source {}: {scope}: {source}", path.display())
            }
            Self::InvalidPredicateSyntax {
                path,
                scope,
                attribute,
                operator,
                source,
            } => write!(
                f,
                "parse Cargo target source {} {scope} `{attribute}`: invalid `{operator}` predicate: {source}",
                path.display()
            ),
            Self::UndeclaredFeatures { path, scope, features } => match scope {
                Some(scope) => write!(
                    f,
                    "Cargo target source {} {scope} references undeclared package features {features:?}",
                    path.display()
                ),
                None => write!(
                    f,
                    "Cargo target source {} references undeclared package features {features:?}",
                    path.display()
                ),
            },
            Self::DuplicateModule { path, module } => write!(
                f,
                "Cargo target source {} declares module `{module}` more than once",
                path.display()
            ),
            Self::AlwaysFalseCfg { path, scope } => write!(
                f,
                "Cargo target source {} has a {scope} `cfg` predicate that is always false",
                path.display()
            ),
            Self::SourceModel { path, message } => {
                write!(f, "parse Cargo target source {}: {message}", path.display())
            }
        }
    }
}

impl std::error::Error for CargoInventoryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WorkspaceMetadata(error) => Some(error),
            Self::ReadManifest { source, .. } | Self::ReadSource { source, .. } => Some(source),
            Self::ParseManifest { source, .. } => Some(source),
            Self::ParseSource { source, .. }
            | Self::ProptestSyntax { source, .. }
            | Self::InvalidPredicateSyntax { source, .. } => Some(source),
            Self::ModuleDeclare { source, .. } => Some(source),
            Self::InvalidManifest { .. }
            | Self::MissingCustomTestHarness { .. }
            | Self::DuplicateWorkspacePackage { .. }
            | Self::UndeclaredFeatures { .. }
            | Self::DuplicateModule { .. }
            | Self::AlwaysFalseCfg { .. }
            | Self::SourceModel { .. } => None,
        }
    }
}

impl From<WorkspaceMetadataError> for CargoInventoryError {
    fn from(error: WorkspaceMetadataError) -> Self {
        Self::WorkspaceMetadata(error)
    }
}
