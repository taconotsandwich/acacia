use std::{fmt, io, path::PathBuf};

use acacia_dev_support::WorkspaceMetadataError;
use acacia_module_files::ModuleDeclareError;

/// Why a Cargo manifest's target settings (`[lib]`, `[[bin]]`, `[[test]]`,
/// `[[example]]`, `[[bench]]`) could not be modeled.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ManifestTargetSettingError {
    LibNotTable,
    SectionNotArray { section: &'static str },
    SectionEntryNotTable { section: &'static str },
    MissingTargetName { section: &'static str },
    DuplicateBenchSetting { section: &'static str, name: String },
    DuplicateHarnessSetting { section: &'static str, name: String },
    NonBooleanSetting { target: &'static str, key: &'static str },
}

impl fmt::Display for ManifestTargetSettingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LibNotTable => f.write_str("`[lib]` must be a table"),
            Self::SectionNotArray { section } => write!(f, "`[[{section}]]` must be an array of tables"),
            Self::SectionEntryNotTable { section } => write!(f, "`[[{section}]]` entry must be a table"),
            Self::MissingTargetName { section } => {
                write!(f, "`[[{section}]]` target settings require a nonempty name")
            }
            Self::DuplicateBenchSetting { section, name } => {
                write!(f, "duplicate `[[{section}]]` bench setting for `{name}`")
            }
            Self::DuplicateHarnessSetting { section, name } => {
                write!(f, "duplicate `[[{section}]]` harness setting for `{name}`")
            }
            Self::NonBooleanSetting { target, key } => write!(f, "`{target}.{key}` must be a boolean"),
        }
    }
}

impl std::error::Error for ManifestTargetSettingError {}

/// Why an item macro's rules could not be proven free of tests or modules.
#[derive(Debug)]
pub enum ItemMacroRuleError {
    HoldsAttribute { macro_name: String, attribute: String },
    HoldsHiddenWiring { macro_name: String, wiring: &'static str },
    HoldsModule { macro_name: String },
    UnresolvedInvocation { macro_name: String, invoked: String },
    MacroDefinition(Box<CargoInventoryError>),
}

impl fmt::Display for ItemMacroRuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HoldsAttribute { macro_name, attribute } => {
                write!(f, "`{macro_name}!` holds `#[{attribute}]`")
            }
            Self::HoldsHiddenWiring { macro_name, wiring } => write!(f, "`{macro_name}!` holds {wiring}"),
            Self::HoldsModule { macro_name } => write!(f, "`{macro_name}!` holds a module"),
            Self::UnresolvedInvocation { macro_name, invoked } => {
                write!(f, "`{macro_name}!` invokes `{invoked}!`, which cannot be resolved")
            }
            Self::MacroDefinition(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ItemMacroRuleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::MacroDefinition(error) => Some(error.as_ref()),
            Self::HoldsAttribute { .. }
            | Self::HoldsHiddenWiring { .. }
            | Self::HoldsModule { .. }
            | Self::UnresolvedInvocation { .. } => None,
        }
    }
}

/// Why a Cargo target's source attributes or item macros could not be modeled.
#[derive(Debug)]
pub enum SourceModelError {
    CfgNotList { scope: String },
    CfgAttrNotList { scope: String },
    CfgAttrIntroducesCfg { scope: String },
    InnerModuleCfg { module: String },
    CfgArity { scope: String, count: usize },
    BareFeature { scope: String },
    UnmodeledCfgOperator { scope: String, operator: String },
    NonLiteralFeature { scope: String },
    EmptyFeature { scope: String },
    MixedAnyBranches { scope: String },
    NotArity { scope: String, count: usize },
    MixedNotBranch { scope: String },
    CfgAttrArity { scope: String, count: usize },
    TestGeneratorAttribute { scope: String, attribute: String },
    MacroWrapsHiddenWiring { scope: String, wiring: &'static str },
    UnresolvedItemMacro { scope: String },
    UnmodeledItemMacro { scope: String, source: ItemMacroRuleError },
    CfgAttrSetsTestAttribute { scope: String, attribute: &'static str },
}

impl fmt::Display for SourceModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CfgNotList { scope } => write!(f, "{scope} `cfg` must contain one predicate"),
            Self::CfgAttrNotList { scope } => write!(f, "{scope} `cfg_attr` must contain arguments"),
            Self::CfgAttrIntroducesCfg { scope } => {
                write!(f, "{scope} `cfg_attr` that introduces `cfg` is not modeled")
            }
            Self::InnerModuleCfg { module } => {
                write!(
                    f,
                    "module `{module}` inner `cfg` is not modeled; gate the `mod` item instead"
                )
            }
            Self::CfgArity { scope, count } => {
                write!(f, "{scope} `cfg`: `cfg` requires exactly one predicate, found {count}")
            }
            Self::BareFeature { scope } => {
                write!(f, "{scope} `cfg`: `feature` must use `feature = \"name\"`")
            }
            Self::UnmodeledCfgOperator { scope, operator } => {
                write!(f, "{scope} `cfg`: unmodeled cfg operator `{operator}`")
            }
            Self::NonLiteralFeature { scope } => {
                write!(f, "{scope} `cfg`: feature predicate value must be a string literal")
            }
            Self::EmptyFeature { scope } => {
                write!(f, "{scope} `cfg`: feature predicate name must be nonempty")
            }
            Self::MixedAnyBranches { scope } => write!(
                f,
                "{scope} `cfg`: mixed feature and non-feature branches inside `any(...)` cannot be projected honestly"
            ),
            Self::NotArity { scope, count } => {
                write!(
                    f,
                    "{scope} `cfg`: `not(...)` requires exactly one predicate, found {count}"
                )
            }
            Self::MixedNotBranch { scope } => write!(
                f,
                "{scope} `cfg`: mixed feature and non-feature predicates inside `not(...)` cannot be projected honestly"
            ),
            Self::CfgAttrArity { scope, count } => write!(
                f,
                "{scope} `cfg_attr`: `cfg_attr(...)` requires one condition and at least one attribute, \
                 found {count} arguments"
            ),
            Self::TestGeneratorAttribute { scope, attribute } => write!(
                f,
                "{scope} attribute `{attribute}` may generate tests, which cannot be modeled"
            ),
            Self::MacroWrapsHiddenWiring { scope, wiring } => {
                write!(f, "{scope} wraps {wiring}, which cannot be resolved")
            }
            Self::UnresolvedItemMacro { scope } => {
                write!(f, "{scope} may expand to tests or modules, which cannot be modeled")
            }
            Self::UnmodeledItemMacro { scope, source } => write!(
                f,
                "{scope} may expand to tests or modules, which cannot be modeled: {source}"
            ),
            Self::CfgAttrSetsTestAttribute { scope, attribute } => {
                write!(f, "{scope} `cfg_attr` that sets `{attribute}` is not modeled")
            }
        }
    }
}

impl std::error::Error for SourceModelError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::UnmodeledItemMacro { source, .. } => Some(source),
            Self::CfgNotList { .. }
            | Self::CfgAttrNotList { .. }
            | Self::CfgAttrIntroducesCfg { .. }
            | Self::InnerModuleCfg { .. }
            | Self::CfgArity { .. }
            | Self::BareFeature { .. }
            | Self::UnmodeledCfgOperator { .. }
            | Self::NonLiteralFeature { .. }
            | Self::EmptyFeature { .. }
            | Self::MixedAnyBranches { .. }
            | Self::NotArity { .. }
            | Self::MixedNotBranch { .. }
            | Self::CfgAttrArity { .. }
            | Self::TestGeneratorAttribute { .. }
            | Self::MacroWrapsHiddenWiring { .. }
            | Self::UnresolvedItemMacro { .. }
            | Self::CfgAttrSetsTestAttribute { .. } => None,
        }
    }
}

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
        source: ManifestTargetSettingError,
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
        source: SourceModelError,
    },
}

impl fmt::Display for CargoInventoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkspaceMetadata(error) => error.fmt(f),
            Self::ReadManifest { path, source } => write!(f, "read {}: {source}", path.display()),
            Self::ParseManifest { path, source } => write!(f, "parse {}: {source}", path.display()),
            Self::InvalidManifest { path, source } => write!(f, "parse {}: {source}", path.display()),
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
            Self::SourceModel { path, source } => {
                write!(f, "parse Cargo target source {}: {source}", path.display())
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
            Self::InvalidManifest { source, .. } => Some(source),
            Self::ParseSource { source, .. }
            | Self::ProptestSyntax { source, .. }
            | Self::InvalidPredicateSyntax { source, .. } => Some(source),
            Self::ModuleDeclare { source, .. } => Some(source),
            Self::SourceModel { source, .. } => Some(source),
            Self::MissingCustomTestHarness { .. }
            | Self::DuplicateWorkspacePackage { .. }
            | Self::UndeclaredFeatures { .. }
            | Self::DuplicateModule { .. }
            | Self::AlwaysFalseCfg { .. } => None,
        }
    }
}

impl From<WorkspaceMetadataError> for CargoInventoryError {
    fn from(error: WorkspaceMetadataError) -> Self {
        Self::WorkspaceMetadata(error)
    }
}
