use std::{collections::BTreeSet, path::Path};

use syn::{punctuated::Punctuated, AttrStyle, Expr, Lit, Meta, MetaList, MetaNameValue, Token};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum FeaturePredicate {
    Feature(String),
    Not(Box<Self>),
    All(Vec<Self>),
    Any(Vec<Self>),
}

pub(super) struct ParsedSourceFeatureGate {
    pub(super) predicate: Option<FeaturePredicate>,
    #[cfg(test)]
    pub(super) has_crate_cfg: bool,
}

impl FeaturePredicate {
    pub(super) fn load(
        path: &Path,
        available_features: &BTreeSet<String>,
    ) -> Result<ParsedSourceFeatureGate, String> {
        let source = std::fs::read_to_string(path)
            .map_err(|error| format!("read Cargo target source {}: {error}", path.display()))?;
        let file = syn::parse_file(&source)
            .map_err(|error| format!("parse Cargo target source {}: {error}", path.display()))?;
        let mut predicates = Vec::new();
        #[cfg(test)]
        let mut has_crate_cfg = false;
        for attribute in file.attrs {
            if !matches!(attribute.style, AttrStyle::Inner(_)) {
                continue;
            }
            if attribute.path().is_ident("cfg_attr") {
                let Meta::List(list) = attribute.meta else {
                    return Err(format!(
                        "parse Cargo target source {}: crate-level `cfg_attr` must contain arguments",
                        path.display()
                    ));
                };
                if cfg_attr_affects_cfg(&list).map_err(|error| {
                    format!(
                        "parse Cargo target source {} crate-level `cfg_attr`: {error}",
                        path.display()
                    )
                })? {
                    return Err(format!(
                        "parse Cargo target source {}: crate-level `cfg_attr` that introduces `cfg` is not modeled",
                        path.display()
                    ));
                }
                continue;
            }
            if !attribute.path().is_ident("cfg") {
                continue;
            }
            #[cfg(test)]
            {
                has_crate_cfg = true;
            }
            let Meta::List(list) = attribute.meta else {
                return Err(format!(
                    "parse Cargo target source {}: crate-level `cfg` must contain one predicate",
                    path.display()
                ));
            };
            let projection = project_list(&list).map_err(|error| {
                format!(
                    "parse Cargo target source {} crate-level `cfg`: {error}",
                    path.display()
                )
            })?;
            match (projection.predicate, projection.constant) {
                (Some(predicate), None) => predicates.push(predicate),
                (None, Some(true)) | (None, None) => {}
                (None, Some(false)) => {
                    return Err(format!(
                        "Cargo target source {} has a crate-level `cfg` predicate that is always false",
                        path.display()
                    ));
                }
                (Some(_), Some(_)) => unreachable!("projection invariant"),
            }
        }
        let Some(predicate) = normalize_all(predicates) else {
            return Ok(ParsedSourceFeatureGate {
                predicate: None,
                #[cfg(test)]
                has_crate_cfg,
            });
        };
        let referenced = predicate.referenced_features();
        let unknown = referenced
            .difference(available_features)
            .cloned()
            .collect::<Vec<_>>();
        if !unknown.is_empty() {
            return Err(format!(
                "Cargo target source {} references undeclared package features {unknown:?}",
                path.display()
            ));
        }
        Ok(ParsedSourceFeatureGate {
            predicate: Some(predicate),
            #[cfg(test)]
            has_crate_cfg,
        })
    }

    pub(crate) fn matches(&self, enabled: &BTreeSet<String>) -> bool {
        match self {
            Self::Feature(feature) => enabled.contains(feature),
            Self::Not(predicate) => !predicate.matches(enabled),
            Self::All(predicates) => predicates
                .iter()
                .all(|predicate| predicate.matches(enabled)),
            Self::Any(predicates) => predicates
                .iter()
                .any(|predicate| predicate.matches(enabled)),
        }
    }

    pub(crate) fn canonical(&self) -> String {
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

    pub(crate) fn is_implied_by_required_features(
        &self,
        required_features: &BTreeSet<String>,
    ) -> bool {
        self.guarantees(required_features).0
    }

    fn referenced_features(&self) -> BTreeSet<String> {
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

fn project_list(list: &MetaList) -> Result<FeatureProjection, String> {
    let predicates = list
        .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .map_err(|error| format!("invalid `{}` predicate: {error}", path_name(&list.path)))?;
    if predicates.len() != 1 {
        return Err(format!(
            "`cfg` requires exactly one predicate, found {}",
            predicates.len()
        ));
    }
    project_meta(predicates.first().expect("one cfg predicate"))
}

fn project_meta(meta: &Meta) -> Result<FeatureProjection, String> {
    match meta {
        Meta::Path(path) => {
            if path.is_ident("feature") {
                return Err("`feature` must use `feature = \"name\"`".to_owned());
            }
            Ok(non_feature_projection())
        }
        Meta::NameValue(value) if value.path.is_ident("feature") => project_feature(value),
        Meta::NameValue(_) => Ok(non_feature_projection()),
        Meta::List(list) if list.path.is_ident("all") => project_all(list),
        Meta::List(list) if list.path.is_ident("any") => project_any(list),
        Meta::List(list) if list.path.is_ident("not") => project_not(list),
        Meta::List(list) => Err(format!(
            "unmodeled cfg operator `{}`",
            path_name(&list.path)
        )),
    }
}

fn project_feature(value: &MetaNameValue) -> Result<FeatureProjection, String> {
    let Expr::Lit(expression) = &value.value else {
        return Err("feature predicate value must be a string literal".to_owned());
    };
    let Lit::Str(feature) = &expression.lit else {
        return Err("feature predicate value must be a string literal".to_owned());
    };
    if feature.value().is_empty() {
        return Err("feature predicate name must be nonempty".to_owned());
    }
    Ok(FeatureProjection {
        predicate: Some(FeaturePredicate::Feature(feature.value())),
        constant: None,
        has_non_feature: false,
    })
}

fn project_all(list: &MetaList) -> Result<FeatureProjection, String> {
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

fn project_any(list: &MetaList) -> Result<FeatureProjection, String> {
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
        return Err(
            "mixed feature and non-feature branches inside `any(...)` cannot be projected honestly"
                .to_owned(),
        );
    }
    let predicate = normalize_any(predicates);
    Ok(FeatureProjection {
        constant: (predicate.is_none() && !has_non_feature).then_some(false),
        predicate,
        has_non_feature,
    })
}

fn project_not(list: &MetaList) -> Result<FeatureProjection, String> {
    let children = nested_meta(list)?;
    if children.len() != 1 {
        return Err(format!(
            "`not(...)` requires exactly one predicate, found {}",
            children.len()
        ));
    }
    let projection = project_meta(children.first().expect("one not predicate"))?;
    match (
        projection.predicate,
        projection.constant,
        projection.has_non_feature,
    ) {
        (Some(_), None, true) => Err(
            "mixed feature and non-feature predicates inside `not(...)` cannot be projected honestly"
                .to_owned(),
        ),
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

fn nested_meta(list: &MetaList) -> Result<Vec<Meta>, String> {
    list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .map(|items| items.into_iter().collect())
        .map_err(|error| format!("invalid `{}` predicate: {error}", path_name(&list.path)))
}

fn cfg_attr_affects_cfg(list: &MetaList) -> Result<bool, String> {
    let items = nested_meta(list)?;
    if items.len() < 2 {
        return Err(format!(
            "`cfg_attr(...)` requires one condition and at least one attribute, found {} arguments",
            items.len()
        ));
    }
    for attribute in &items[1..] {
        if attribute.path().is_ident("cfg") {
            return Ok(true);
        }
        if let Meta::List(nested) = attribute {
            if nested.path.is_ident("cfg_attr") && cfg_attr_affects_cfg(nested)? {
                return Ok(true);
            }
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

fn normalize_group(
    predicates: Vec<FeaturePredicate>,
    conjunction: bool,
) -> Option<FeaturePredicate> {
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
#[path = "../../../../../../tests/verify/evidence/configuration/selection/target_inventory/model/feature_gate/mod.rs"]
mod tests;
