use std::{io, path::PathBuf};

use acacia_dev_support::WorkspaceMetadataError;
use acacia_module_files::ModuleDeclareError;

/// Why a Cargo manifest's target settings (`[lib]`, `[[bin]]`, `[[test]]`,
/// `[[example]]`, `[[bench]]`) could not be modeled.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ManifestTargetSettingError {
    #[error("`[lib]` must be a table")]
    LibNotTable,
    #[error("`[[{section}]]` must be an array of tables")]
    SectionNotArray { section: &'static str },
    #[error("`[[{section}]]` entry must be a table")]
    SectionEntryNotTable { section: &'static str },
    #[error("`[[{section}]]` target settings require a nonempty name")]
    MissingTargetName { section: &'static str },
    #[error("duplicate `[[{section}]]` bench setting for `{name}`")]
    DuplicateBenchSetting { section: &'static str, name: String },
    #[error("duplicate `[[{section}]]` harness setting for `{name}`")]
    DuplicateHarnessSetting { section: &'static str, name: String },
    #[error("`{target}.{key}` must be a boolean")]
    NonBooleanSetting { target: &'static str, key: &'static str },
}

/// Why an item macro's rules could not be proven free of tests or modules.
#[derive(Debug, thiserror::Error)]
pub enum ItemMacroRuleError {
    #[error("`{macro_name}!` holds `#[{attribute}]`")]
    HoldsAttribute { macro_name: String, attribute: String },
    #[error("`{macro_name}!` holds {wiring}")]
    HoldsHiddenWiring { macro_name: String, wiring: &'static str },
    #[error("`{macro_name}!` holds a module")]
    HoldsModule { macro_name: String },
    #[error("`{macro_name}!` invokes `{invoked}!`, which cannot be resolved")]
    UnresolvedInvocation { macro_name: String, invoked: String },
    #[error("{0}")]
    MacroDefinition(#[source] Box<CargoInventoryError>),
}

/// Why a Cargo target's source attributes or item macros could not be modeled.
#[derive(Debug, thiserror::Error)]
pub enum SourceModelError {
    #[error("{scope} `cfg` must contain one predicate")]
    CfgNotList { scope: String },
    #[error("{scope} `cfg_attr` must contain arguments")]
    CfgAttrNotList { scope: String },
    #[error("{scope} `cfg_attr` that introduces `cfg` is not modeled")]
    CfgAttrIntroducesCfg { scope: String },
    #[error("module `{module}` inner `cfg` is not modeled; gate the `mod` item instead")]
    InnerModuleCfg { module: String },
    #[error("{scope} `cfg`: `cfg` requires exactly one predicate, found {count}")]
    CfgArity { scope: String, count: usize },
    #[error("{scope} `cfg`: `feature` must use `feature = \"name\"`")]
    BareFeature { scope: String },
    #[error("{scope} `cfg`: unmodeled cfg operator `{operator}`")]
    UnmodeledCfgOperator { scope: String, operator: String },
    #[error("{scope} `cfg`: feature predicate value must be a string literal")]
    NonLiteralFeature { scope: String },
    #[error("{scope} `cfg`: feature predicate name must be nonempty")]
    EmptyFeature { scope: String },
    #[error("{scope} `cfg`: mixed feature and non-feature branches inside `any(...)` cannot be projected honestly")]
    MixedAnyBranches { scope: String },
    #[error("{scope} `cfg`: `not(...)` requires exactly one predicate, found {count}")]
    NotArity { scope: String, count: usize },
    #[error("{scope} `cfg`: mixed feature and non-feature predicates inside `not(...)` cannot be projected honestly")]
    MixedNotBranch { scope: String },
    #[error(
        "{scope} `cfg_attr`: `cfg_attr(...)` requires one condition and at least one attribute, \
         found {count} arguments"
    )]
    CfgAttrArity { scope: String, count: usize },
    #[error("{scope} attribute `{attribute}` may generate tests, which cannot be modeled")]
    TestGeneratorAttribute { scope: String, attribute: String },
    #[error("{scope} wraps {wiring}, which cannot be resolved")]
    MacroWrapsHiddenWiring { scope: String, wiring: &'static str },
    #[error("{scope} may expand to tests or modules, which cannot be modeled")]
    UnresolvedItemMacro { scope: String },
    #[error("{scope} may expand to tests or modules, which cannot be modeled: {source}")]
    UnmodeledItemMacro {
        scope: String,
        #[source]
        source: ItemMacroRuleError,
    },
    #[error("{scope} `cfg_attr` that sets `{attribute}` is not modeled")]
    CfgAttrSetsTestAttribute { scope: String, attribute: &'static str },
}

/// Failure while loading Cargo workspace inventory, manifest target settings,
/// or source feature gates and test modules.
#[derive(Debug, thiserror::Error)]
pub enum CargoInventoryError {
    #[error("{0}")]
    WorkspaceMetadata(#[from] WorkspaceMetadataError),
    #[error("read {}: {source}", path.display())]
    ReadManifest {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("parse {}: {source}", path.display())]
    ParseManifest {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("parse {}: {source}", path.display())]
    InvalidManifest {
        path: PathBuf,
        #[source]
        source: ManifestTargetSettingError,
    },
    #[error("{package} declares custom test harness `{harness}` but Cargo metadata omits it")]
    MissingCustomTestHarness { package: String, harness: String },
    #[error("Cargo metadata contains duplicate workspace package `{package}`")]
    DuplicateWorkspacePackage { package: String },
    #[error("read Cargo target source {}: {source}", path.display())]
    ReadSource {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("parse Cargo target source {}: {source}", path.display())]
    ParseSource {
        path: PathBuf,
        #[source]
        source: syn::Error,
    },
    #[error("parse Cargo target source {}: {source}", path.display())]
    ModuleDeclare {
        path: PathBuf,
        #[source]
        source: ModuleDeclareError,
    },
    #[error("parse Cargo target source {}: {scope}: {source}", path.display())]
    ProptestSyntax {
        path: PathBuf,
        scope: String,
        #[source]
        source: syn::Error,
    },
    #[error(
        "parse Cargo target source {} {scope} `{attribute}`: invalid `{operator}` predicate: {source}",
        path.display()
    )]
    InvalidPredicateSyntax {
        path: PathBuf,
        scope: String,
        attribute: &'static str,
        operator: String,
        #[source]
        source: syn::Error,
    },
    #[error(
        "Cargo target source {}{} references undeclared package features {features:?}",
        path.display(),
        scope.as_ref().map(|scope| format!(" {scope}")).unwrap_or_default()
    )]
    UndeclaredFeatures {
        path: PathBuf,
        scope: Option<String>,
        features: Vec<String>,
    },
    #[error("Cargo target source {} declares module `{module}` more than once", path.display())]
    DuplicateModule { path: PathBuf, module: String },
    #[error("Cargo target source {} has a {scope} `cfg` predicate that is always false", path.display())]
    AlwaysFalseCfg { path: PathBuf, scope: String },
    #[error("parse Cargo target source {}: {source}", path.display())]
    SourceModel {
        path: PathBuf,
        #[source]
        source: SourceModelError,
    },
}
