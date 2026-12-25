//! Which asset types, and which dependencies between them, a game's role
//! loads.
//!
//! The catalog lists, per package, the asset types its runtime loads
//! (`EnginePackageSpec::asset_types`). A type is outside a role when some
//! package of the project lists it and no package in the role's runtime set
//! does. A type no package lists belongs to every role.
//!
//! A dedicated server also does without some dependencies of the types it
//! loads: each package of its runtime set declares, per asset type, the ones its
//! server loader never asks for
//! (`EnginePackageSpec::server_dropped_dependencies`).

use std::collections::{HashMap, HashSet};

use crate::{ResolvedEnginePackages, catalog, engine_packages_for_role};

/// The catalog type name of an imported node asset.
pub const NODE_ASSET_TYPE: &str = "acacia.node.nodeasset";

/// What a role does with one asset type.
#[derive(Debug, PartialEq, Eq)]
pub enum RoleAssetType {
    /// The role loads the type, or no package claims it.
    Kept,
    /// A package of the project loads the type, but none of them runs in the
    /// role.
    OutsideRole,
    /// Every package that loads the type is disabled in the project.
    NeedsPackage(Vec<&'static str>),
}

/// What one role of a project does with every asset type the catalog lists.
pub struct RoleAssetTypes {
    listed_by: HashMap<&'static str, Vec<&'static str>>,
    in_role: HashSet<&'static str>,
    enabled: HashSet<&'static str>,
    /// The declared (asset type, dependency type) pairs. Empty for a client.
    dropped: HashSet<(&'static str, &'static str)>,
}

impl RoleAssetTypes {
    /// The asset types of a project that enables `packages`, for the role
    /// `server` selects as in [`crate::engine_package_runs_in_role`].
    pub fn new(packages: &ResolvedEnginePackages, server: bool) -> Self {
        let running = engine_packages_for_role(packages, server);
        let mut listed_by: HashMap<&'static str, Vec<&'static str>> = HashMap::new();
        let mut in_role = HashSet::new();
        let mut enabled = HashSet::new();
        let mut dropped = HashSet::new();
        for spec in catalog() {
            let runs = running.iter().any(|package| package == spec.id);
            if server && runs {
                for entry in spec.server_dropped_dependencies {
                    dropped.extend(
                        entry
                            .dependency_types
                            .iter()
                            .map(|dependency| (entry.asset_type, *dependency)),
                    );
                }
            }
            for type_name in spec.asset_types {
                listed_by.entry(type_name).or_default().push(spec.id);
                if runs {
                    in_role.insert(*type_name);
                }
                if packages.contains(spec.id) {
                    enabled.insert(*type_name);
                }
            }
        }
        Self {
            listed_by,
            in_role,
            enabled,
            dropped,
        }
    }

    pub fn classify(&self, type_name: &str) -> RoleAssetType {
        let Some(packages) = self.listed_by.get(type_name) else {
            return RoleAssetType::Kept;
        };
        if self.in_role.contains(type_name) {
            RoleAssetType::Kept
        } else if self.enabled.contains(type_name) {
            RoleAssetType::OutsideRole
        } else {
            RoleAssetType::NeedsPackage(packages.clone())
        }
    }

    /// Whether the role does without the dependencies of `dependency_type` in
    /// assets of `asset_type`: those a package it runs declares, and those of a
    /// node to a type outside the role, because the role's nodes lack the
    /// components that name them. The loader of any other asset asks for its
    /// dependencies, so an edge this keeps to a type the role does not load is
    /// a fault in the project.
    pub fn drops_dependency(&self, asset_type: &str, dependency_type: &str) -> bool {
        self.dropped.contains(&(asset_type, dependency_type))
            || (asset_type == NODE_ASSET_TYPE && self.classify(dependency_type) == RoleAssetType::OutsideRole)
    }
}

#[cfg(test)]
#[path = "tests/role_asset_types/mod.rs"]
mod tests;
