use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_module_files::{DeclaredModule, included_file, is_ident};
use syn::{
    AttrStyle, Attribute, Expr, Item, Lit, Meta, MetaList, MetaNameValue, Token, ext::IdentExt, punctuated::Punctuated,
};

use super::CargoInventoryError;
use item_macros::ItemMacros;
pub use item_macros::MacroLibraries;
pub use module_tests::{GatedModule, ModuleTest, first_test, possibly_contains_test};
use module_tests::{module_tests, root_tests};

#[path = "item_macros.rs"]
mod item_macros;
#[path = "module_tests.rs"]
mod module_tests;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FeaturePredicate {
    Feature(String),
    Not(Box<Self>),
    All(Vec<Self>),
    Any(Vec<Self>),
}

pub(super) struct ParsedSourceFeatureGate {
    pub(super) predicate: Option<FeaturePredicate>,
    /// The root's top-level `mod` items, including those its `include!`s
    /// splice, whose `cfg`s project, by name, with their feature predicates.
    pub(super) modules: BTreeMap<String, Option<FeaturePredicate>>,
    #[cfg(test)]
    pub(super) has_crate_cfg: bool,
}

impl FeaturePredicate {
    pub(super) fn load(
        path: &Path,
        available_features: &BTreeSet<String>,
    ) -> Result<ParsedSourceFeatureGate, CargoInventoryError> {
        let file = parse_source(path)?;
        let mut spliced = Vec::new();
        spliced_modules(path, &file.items, &[], &mut spliced)?;
        let modules = spliced
            .into_iter()
            .filter_map(|(name, attributes)| {
                let outer = attributes.iter().filter(|attribute| !is_inner(attribute));
                // What cannot be projected is left out, as never built.
                let gate = attribute_gate(outer, path, "module").ok()?;
                Some((name, gate))
            })
            .collect();
        let inner = file.attrs.iter().filter(|attribute| is_inner(attribute));
        #[cfg(test)]
        let has_crate_cfg = inner.clone().any(|attribute| is_ident(attribute.path(), "cfg"));
        let predicate = attribute_gate(inner, path, "crate-level")?;
        if let Some(predicate) = &predicate {
            let unknown = undeclared_features(predicate, available_features);
            if !unknown.is_empty() {
                return Err(CargoInventoryError::UndeclaredFeatures {
                    path: path.to_path_buf(),
                    scope: None,
                    features: unknown,
                });
            }
        }
        Ok(ParsedSourceFeatureGate {
            predicate,
            modules,
            #[cfg(test)]
            has_crate_cfg,
        })
    }

    /// The feature-gated top-level `mod` items of the crate root at `path`,
    /// by module name, and the tests outside them. A module's gate is the
    /// conjunction of its outer `cfg`s and those of the `include!`s that
    /// splice it into the root, projected and checked as the root's own gate
    /// is; a module whose gate projects to no feature predicate holds
    /// ungated tests. A `cfg` in the module's own file or block, or one a
    /// `cfg_attr` introduces, is rejected: the gate belongs on the `mod`
    /// item.
    pub(super) fn load_module_gates(
        path: &Path,
        available_features: &BTreeSet<String>,
        libraries: &MacroLibraries,
    ) -> Result<(BTreeMap<String, GatedModule>, Vec<ModuleTest>), CargoInventoryError> {
        let file = parse_source(path)?;
        let macros = ItemMacros::new(path, libraries);
        let (mut ungated, modules) = root_tests(path, &file.items, &macros)?;
        let mut gated = BTreeMap::new();
        let mut names = BTreeSet::new();
        for top in modules {
            let module = &top.item;
            let name = module.ident.unraw().to_string();
            if !names.insert(name.clone()) {
                return Err(CargoInventoryError::DuplicateModule {
                    path: path.to_path_buf(),
                    module: name,
                });
            }
            let declaration =
                top.context
                    .declare(module, Path::is_file)
                    .map_err(|source| CargoInventoryError::ModuleDeclare {
                        path: top.file.clone(),
                        source,
                    })?;
            match declaration.module {
                DeclaredModule::Inline(_) => reject_inner_gates(&module.attrs, &top.file, &name)?,
                DeclaredModule::File(module_path, _) => {
                    reject_inner_gates(&parse_source(&module_path)?.attrs, &module_path, &name)?
                }
            }
            let outer = module.attrs.iter().filter(|attribute| !is_inner(attribute));
            let gate = attribute_gate(outer, &top.file, &format!("module `{name}`"))?;
            let tests = module_tests(&top, &macros)?;
            match normalize_all(top.gates.iter().cloned().chain(gate).collect()) {
                Some(predicate) => {
                    check_features(&predicate, available_features, path, &format!("module `{name}`"))?;
                    gated.insert(name, GatedModule { predicate, tests });
                }
                None => ungated.extend(tests),
            }
        }
        for (test, gate) in gated
            .values()
            .flat_map(|module| &module.tests)
            .chain(&ungated)
            .filter_map(|test| Some((test, test.gate.as_ref()?)))
        {
            check_features(gate, available_features, path, &format!("test `{}`", test.name))?;
        }
        Ok((gated, ungated))
    }

    pub fn matches(&self, enabled: &BTreeSet<String>) -> bool {
        match self {
            Self::Feature(feature) => enabled.contains(feature),
            Self::Not(predicate) => !predicate.matches(enabled),
            Self::All(predicates) => predicates.iter().all(|predicate| predicate.matches(enabled)),
            Self::Any(predicates) => predicates.iter().any(|predicate| predicate.matches(enabled)),
        }
    }

    pub fn canonical(&self) -> String {
        match self {
            Self::Feature(feature) => format!("+{feature}"),
            Self::Not(predicate) => match predicate.as_ref() {
                Self::Feature(feature) => format!("-{feature}"),
                _ => format!("not({})", predicate.canonical()),
            },
            Self::All(predicates) => canonical_group("all", predicates),
            Self::Any(predicates) => canonical_group("any", predicates),
        }
    }

    pub fn is_implied_by_required_features(&self, required_features: &BTreeSet<String>) -> bool {
        self.guarantees(required_features).0
    }

    pub fn referenced_features(&self) -> BTreeSet<String> {
        let mut features = BTreeSet::new();
        self.collect_referenced_features(&mut features);
        features
    }

    fn collect_referenced_features(&self, features: &mut BTreeSet<String>) {
        match self {
            Self::Feature(feature) => {
                features.insert(feature.clone());
            }
            Self::Not(predicate) => predicate.collect_referenced_features(features),
            Self::All(predicates) | Self::Any(predicates) => {
                for predicate in predicates {
                    predicate.collect_referenced_features(features);
                }
            }
        }
    }

    fn guarantees(&self, required_features: &BTreeSet<String>) -> (bool, bool) {
        match self {
            Self::Feature(feature) => (required_features.contains(feature), false),
            Self::Not(predicate) => {
                let (always_true, always_false) = predicate.guarantees(required_features);
                (always_false, always_true)
            }
            Self::All(predicates) => (
                predicates
                    .iter()
                    .all(|predicate| predicate.guarantees(required_features).0),
                predicates
                    .iter()
                    .any(|predicate| predicate.guarantees(required_features).1),
            ),
            Self::Any(predicates) => (
                predicates
                    .iter()
                    .any(|predicate| predicate.guarantees(required_features).0),
                predicates
                    .iter()
                    .all(|predicate| predicate.guarantees(required_features).1),
            ),
        }
    }
}

/// The top-level `mod` items among `items` of `file`, including those the
/// `include!`s among them splice, by name, each with the attributes of the
/// `include!`s around it, `outer`, before its own.
fn spliced_modules(
    file: &Path,
    items: &[Item],
    outer: &[Attribute],
    modules: &mut Vec<(String, Vec<Attribute>)>,
) -> Result<(), CargoInventoryError> {
    for item in items {
        match item {
            Item::Mod(module) => modules.push((
                module.ident.unraw().to_string(),
                outer.iter().chain(&module.attrs).cloned().collect(),
            )),
            Item::Macro(item) => {
                if let Some((_, included)) = included_file(file, &item.mac) {
                    let outer = outer.iter().chain(&item.attrs).cloned().collect::<Vec<_>>();
                    let items = parse_source(&included)?.items;
                    spliced_modules(&included, &items, &outer, modules)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_source(path: &Path) -> Result<syn::File, CargoInventoryError> {
    let source = std::fs::read_to_string(path).map_err(|source| CargoInventoryError::ReadSource {
        path: path.to_path_buf(),
        source,
    })?;
    syn::parse_file(&source).map_err(|source| CargoInventoryError::ParseSource {
        path: path.to_path_buf(),
        source,
    })
}

fn is_inner(attribute: &Attribute) -> bool {
    matches!(attribute.style, AttrStyle::Inner(_))
}

/// The conjunction of the feature predicates of the `cfg`s among
/// `attributes`, which gate `scope` of the source at `path`.
pub fn attribute_gate<'a>(
    attributes: impl IntoIterator<Item = &'a Attribute>,
    path: &Path,
    scope: &str,
) -> Result<Option<FeaturePredicate>, CargoInventoryError> {
    let mut predicates = Vec::new();
    for attribute in attributes {
        if is_ident(attribute.path(), "cfg_attr") {
            reject_cfg_attr_cfg(attribute, path, scope)?;
            continue;
        }
        if !is_ident(attribute.path(), "cfg") {
            continue;
        }
        let Meta::List(list) = &attribute.meta else {
            return Err(CargoInventoryError::SourceModel {
                path: path.to_path_buf(),
                message: format!("{scope} `cfg` must contain one predicate"),
            });
        };
        let projection = project_list(list).map_err(|error| error.into_inventory_error(path, scope, "cfg"))?;
        match (projection.predicate, projection.constant) {
            (Some(predicate), None) => predicates.push(predicate),
            (None, Some(true)) | (None, None) => {}
            (None, Some(false)) => {
                return Err(CargoInventoryError::AlwaysFalseCfg {
                    path: path.to_path_buf(),
                    scope: scope.to_owned(),
                });
            }
            (Some(_), Some(_)) => unreachable!("projection invariant"),
        }
    }
    Ok(normalize_all(predicates))
}

fn reject_cfg_attr_cfg(attribute: &Attribute, path: &Path, scope: &str) -> Result<(), CargoInventoryError> {
    let Meta::List(list) = &attribute.meta else {
        return Err(CargoInventoryError::SourceModel {
            path: path.to_path_buf(),
            message: format!("{scope} `cfg_attr` must contain arguments"),
        });
    };
    if cfg_attr_affects_cfg(list).map_err(|error| error.into_inventory_error(path, scope, "cfg_attr"))? {
        return Err(CargoInventoryError::SourceModel {
            path: path.to_path_buf(),
            message: format!("{scope} `cfg_attr` that introduces `cfg` is not modeled"),
        });
    }
    Ok(())
}

/// Rejects an inner `cfg` of module `name`, read from `path`, and an inner
/// `cfg_attr` that introduces one: either would gate the module unseen.
fn reject_inner_gates(attributes: &[Attribute], path: &Path, name: &str) -> Result<(), CargoInventoryError> {
    let scope = format!("module `{name}` inner");
    for attribute in attributes.iter().filter(|attribute| is_inner(attribute)) {
        if is_ident(attribute.path(), "cfg") {
            return Err(CargoInventoryError::SourceModel {
                path: path.to_path_buf(),
                message: format!("{scope} `cfg` is not modeled; gate the `mod` item instead"),
            });
        }
        if is_ident(attribute.path(), "cfg_attr") {
            reject_cfg_attr_cfg(attribute, path, &scope)?;
        }
    }
    Ok(())
}

/// Rejects a gate of `scope` in the crate root at `path` that names a
/// feature the package does not declare.
fn check_features(
    predicate: &FeaturePredicate,
    available_features: &BTreeSet<String>,
    path: &Path,
    scope: &str,
) -> Result<(), CargoInventoryError> {
    let unknown = undeclared_features(predicate, available_features);
    if unknown.is_empty() {
        return Ok(());
    }
    Err(CargoInventoryError::UndeclaredFeatures {
        path: path.to_path_buf(),
        scope: Some(scope.to_owned()),
        features: unknown,
    })
}

fn undeclared_features(predicate: &FeaturePredicate, available_features: &BTreeSet<String>) -> Vec<String> {
    predicate
        .referenced_features()
        .difference(available_features)
        .cloned()
        .collect()
}

fn canonical_group(operator: &str, predicates: &[FeaturePredicate]) -> String {
    format!(
        "{operator}({})",
        predicates
            .iter()
            .map(FeaturePredicate::canonical)
            .collect::<Vec<_>>()
            .join(",")
    )
}

struct FeatureProjection {
    predicate: Option<FeaturePredicate>,
    constant: Option<bool>,
    has_non_feature: bool,
}

enum ProjectionError {
    Syn { operator: String, source: syn::Error },
    CfgArity(usize),
    BareFeature,
    UnmodeledOperator(String),
    NonLiteralFeature,
    EmptyFeature,
    MixedAnyBranches,
    NotArity(usize),
    MixedNotBranch,
    CfgAttrArity(usize),
}

impl ProjectionError {
    fn into_inventory_error(self, path: &Path, scope: &str, attribute: &'static str) -> CargoInventoryError {
        let message = match self {
            Self::Syn { operator, source } => {
                return CargoInventoryError::InvalidPredicateSyntax {
                    path: path.to_path_buf(),
                    scope: scope.to_owned(),
                    attribute,
                    operator,
                    source,
                };
            }
            Self::CfgArity(count) => format!("`cfg` requires exactly one predicate, found {count}"),
            Self::BareFeature => "`feature` must use `feature = \"name\"`".to_owned(),
            Self::UnmodeledOperator(operator) => format!("unmodeled cfg operator `{operator}`"),
            Self::NonLiteralFeature => "feature predicate value must be a string literal".to_owned(),
            Self::EmptyFeature => "feature predicate name must be nonempty".to_owned(),
            Self::MixedAnyBranches => {
                "mixed feature and non-feature branches inside `any(...)` cannot be projected honestly".to_owned()
            }
            Self::NotArity(count) => format!("`not(...)` requires exactly one predicate, found {count}"),
            Self::MixedNotBranch => {
                "mixed feature and non-feature predicates inside `not(...)` cannot be projected honestly".to_owned()
            }
            Self::CfgAttrArity(count) => {
                format!("`cfg_attr(...)` requires one condition and at least one attribute, found {count} arguments")
            }
        };
        CargoInventoryError::SourceModel {
            path: path.to_path_buf(),
            message: format!("{scope} `{attribute}`: {message}"),
        }
    }
}

fn project_list(list: &MetaList) -> Result<FeatureProjection, ProjectionError> {
    let predicates = list
        .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .map_err(|source| ProjectionError::Syn {
            operator: path_name(&list.path),
            source,
        })?;
    if predicates.len() != 1 {
        return Err(ProjectionError::CfgArity(predicates.len()));
    }
    project_meta(predicates.first().expect("one cfg predicate"))
}

fn project_meta(meta: &Meta) -> Result<FeatureProjection, ProjectionError> {
    match meta {
        Meta::Path(path) => {
            if is_ident(path, "feature") {
                return Err(ProjectionError::BareFeature);
            }
            Ok(non_feature_projection())
        }
        Meta::NameValue(value) if is_ident(&value.path, "feature") => project_feature(value),
        Meta::NameValue(_) => Ok(non_feature_projection()),
        Meta::List(list) if is_ident(&list.path, "all") => project_all(list),
        Meta::List(list) if is_ident(&list.path, "any") => project_any(list),
        Meta::List(list) if is_ident(&list.path, "not") => project_not(list),
        Meta::List(list) => Err(ProjectionError::UnmodeledOperator(path_name(&list.path))),
    }
}

fn project_feature(value: &MetaNameValue) -> Result<FeatureProjection, ProjectionError> {
    let Expr::Lit(expression) = &value.value else {
        return Err(ProjectionError::NonLiteralFeature);
    };
    let Lit::Str(feature) = &expression.lit else {
        return Err(ProjectionError::NonLiteralFeature);
    };
    if feature.value().is_empty() {
        return Err(ProjectionError::EmptyFeature);
    }
    Ok(FeatureProjection {
        predicate: Some(FeaturePredicate::Feature(feature.value())),
        constant: None,
        has_non_feature: false,
    })
}

fn project_all(list: &MetaList) -> Result<FeatureProjection, ProjectionError> {
    let children = nested_meta(list)?;
    let mut predicates = Vec::new();
    let mut has_non_feature = false;
    for child in children {
        let projection = project_meta(&child)?;
        if projection.constant == Some(false) {
            return Ok(constant_projection(false));
        }
        if let Some(predicate) = projection.predicate {
            predicates.push(predicate);
        }
        has_non_feature |= projection.has_non_feature;
    }
    let predicate = normalize_all(predicates);
    Ok(FeatureProjection {
        constant: (predicate.is_none() && !has_non_feature).then_some(true),
        predicate,
        has_non_feature,
    })
}

fn project_any(list: &MetaList) -> Result<FeatureProjection, ProjectionError> {
    let children = nested_meta(list)?;
    let mut predicates = Vec::new();
    let mut has_non_feature = false;
    for child in children {
        let projection = project_meta(&child)?;
        if projection.constant == Some(true) {
            return Ok(constant_projection(true));
        }
        has_non_feature |= projection.has_non_feature;
        if let Some(predicate) = projection.predicate {
            predicates.push(predicate);
        }
    }
    if has_non_feature && !predicates.is_empty() {
        return Err(ProjectionError::MixedAnyBranches);
    }
    let predicate = normalize_any(predicates);
    Ok(FeatureProjection {
        constant: (predicate.is_none() && !has_non_feature).then_some(false),
        predicate,
        has_non_feature,
    })
}

fn project_not(list: &MetaList) -> Result<FeatureProjection, ProjectionError> {
    let children = nested_meta(list)?;
    if children.len() != 1 {
        return Err(ProjectionError::NotArity(children.len()));
    }
    let projection = project_meta(children.first().expect("one not predicate"))?;
    match (projection.predicate, projection.constant, projection.has_non_feature) {
        (Some(_), None, true) => Err(ProjectionError::MixedNotBranch),
        (Some(predicate), None, false) => Ok(FeatureProjection {
            predicate: Some(normalize_not(predicate)),
            constant: None,
            has_non_feature: false,
        }),
        (None, Some(value), false) => Ok(constant_projection(!value)),
        (None, None, true) => Ok(non_feature_projection()),
        _ => unreachable!("projection invariant"),
    }
}

fn nested_meta(list: &MetaList) -> Result<Vec<Meta>, ProjectionError> {
    list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .map(|items| items.into_iter().collect())
        .map_err(|source| ProjectionError::Syn {
            operator: path_name(&list.path),
            source,
        })
}

fn cfg_attr_affects_cfg(list: &MetaList) -> Result<bool, ProjectionError> {
    let items = nested_meta(list)?;
    if items.len() < 2 {
        return Err(ProjectionError::CfgAttrArity(items.len()));
    }
    for attribute in &items[1..] {
        if is_ident(attribute.path(), "cfg") {
            return Ok(true);
        }
        if let Meta::List(nested) = attribute
            && is_ident(&nested.path, "cfg_attr")
            && cfg_attr_affects_cfg(nested)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn non_feature_projection() -> FeatureProjection {
    FeatureProjection {
        predicate: None,
        constant: None,
        has_non_feature: true,
    }
}

fn constant_projection(value: bool) -> FeatureProjection {
    FeatureProjection {
        predicate: None,
        constant: Some(value),
        has_non_feature: false,
    }
}

fn normalize_not(predicate: FeaturePredicate) -> FeaturePredicate {
    match predicate {
        FeaturePredicate::Not(inner) => *inner,
        predicate => FeaturePredicate::Not(Box::new(predicate)),
    }
}

fn normalize_all(predicates: Vec<FeaturePredicate>) -> Option<FeaturePredicate> {
    normalize_group(predicates, true)
}

fn normalize_any(predicates: Vec<FeaturePredicate>) -> Option<FeaturePredicate> {
    normalize_group(predicates, false)
}

fn normalize_group(predicates: Vec<FeaturePredicate>, conjunction: bool) -> Option<FeaturePredicate> {
    let mut flattened = Vec::new();
    for predicate in predicates {
        match (conjunction, predicate) {
            (true, FeaturePredicate::All(children)) | (false, FeaturePredicate::Any(children)) => {
                flattened.extend(children)
            }
            (_, predicate) => flattened.push(predicate),
        }
    }
    flattened.sort_by_key(FeaturePredicate::canonical);
    flattened.dedup();
    match flattened.len() {
        0 => None,
        1 => flattened.pop(),
        _ if conjunction => Some(FeaturePredicate::All(flattened)),
        _ => Some(FeaturePredicate::Any(flattened)),
    }
}

fn path_name(path: &syn::Path) -> String {
    path.segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect::<Vec<_>>()
        .join("::")
}

#[cfg(test)]
#[path = "../tests/cargo_inventory/feature_gate/mod.rs"]
mod tests;
