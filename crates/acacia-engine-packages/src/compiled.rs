//! The engine packages a crate is compiled with, as its build script reports
//! them, so a host refuses a project package it lacks instead of running the
//! project without it.

use std::collections::BTreeSet;

use crate::{CargoFeatureContext, cargo_features_for_package, packages_enabled_by_cargo_features};

/// Run from a build script: tell rustc the engine packages this crate is
/// compiled with in `context`. The crate reads them as
/// `env!("ACACIA_COMPILED_ENGINE_PACKAGES")`.
pub fn emit_compiled_packages(context: CargoFeatureContext) {
    println!(
        "cargo:rustc-env=ACACIA_COMPILED_ENGINE_PACKAGES={}",
        packages_enabled_by_cargo_features(context).join(",")
    );
}

/// A requested engine package that a build lacks, with the features it needs
/// in the build's context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UncompiledPackage {
    pub package: String,
    pub features: &'static [&'static str],
}

/// The first of `requested` whose features in `context` are missing from a
/// build that reported `compiled`, the list [`emit_compiled_packages`] writes.
/// A package with no features in `context` needs nothing compiled.
pub fn first_uncompiled_package<'a>(
    context: CargoFeatureContext,
    compiled: &str,
    requested: impl IntoIterator<Item = &'a str>,
) -> Option<UncompiledPackage> {
    let compiled = compiled
        .split(',')
        .filter(|package| !package.is_empty())
        .collect::<BTreeSet<_>>();
    requested.into_iter().find_map(|package| {
        let features = cargo_features_for_package(context, package);
        (!features.is_empty() && !compiled.contains(package)).then(|| UncompiledPackage {
            package: package.to_owned(),
            features,
        })
    })
}

#[cfg(test)]
#[path = "tests/compiled/mod.rs"]
mod tests;
