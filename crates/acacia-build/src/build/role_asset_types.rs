//! Which asset types a build packs for its role.
//!
//! The catalog lists, per package, the asset types its runtime loads
//! (`EnginePackageSpec::asset_types`). A type is excluded for a role when some
//! package lists it and no package in the role's runtime set does. A type no
//! package lists is kept in every role.
//!
//! A dedicated server also does without some dependencies of the types it
//! loads: each package of its runtime set declares, per asset type, the ones its
//! server loader never asks for
//! (`EnginePackageSpec::server_dropped_dependencies`).

use std::collections::{HashMap, HashSet};

use acacia_asset::RuntimeRole;
use acacia_import::AuthoringComponents;
use acacia_node::NodeFile;

use super::BuildContext;

/// What a role does with one asset type.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum RoleAssetType {
    /// The role loads the type, or no package claims it.
    Kept,
    /// A package of the project loads the type, but none of them runs in the
    /// role.
    OutsideRole,
    /// Every package that loads the type is disabled in the project.
    NeedsPackage(Vec<&'static str>),
}

/// The classification of every asset type the catalog lists, for one build.
pub(super) struct RoleAssetTypes {
    listed_by: HashMap<&'static str, Vec<&'static str>>,
    in_role: HashSet<&'static str>,
    enabled: HashSet<&'static str>,
    /// The declared (asset type, dependency type) pairs. Empty for a client.
    dropped: HashSet<(&'static str, &'static str)>,
}

impl RoleAssetTypes {
    pub(super) fn new(ctx: &BuildContext) -> Self {
        let mut listed_by: HashMap<&'static str, Vec<&'static str>> = HashMap::new();
        let mut in_role = HashSet::new();
        let mut enabled = HashSet::new();
        let mut dropped = HashSet::new();
        for spec in acacia_engine_packages::catalog() {
            if ctx.role == RuntimeRole::Server && ctx.runtime_includes(spec.id) {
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
                if ctx.runtime_includes(spec.id) {
                    in_role.insert(*type_name);
                }
                if ctx.engine_packages.contains(spec.id) {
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

    /// Whether the role does without the dependencies of `dependency_type` in
    /// assets of `asset_type`.
    pub(super) fn drops(&self, asset_type: &str, dependency_type: &str) -> bool {
        self.dropped.contains(&(asset_type, dependency_type))
    }

    pub(super) fn classify(&self, type_name: &str) -> RoleAssetType {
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
}

/// Leaves out of `node_file` the nodes and components that do not belong in
/// this build's role, with the components of packages outside its runtime
/// set, and returns their names, or an issue for each node whose role is
/// wrong ([`AuthoringComponents::filter_for_role`]).
pub(super) fn filter_nodes_for_role(
    ctx: &BuildContext,
    components: &AuthoringComponents,
    node_file: &mut NodeFile,
) -> Result<Vec<String>, Vec<String>> {
    components.filter_for_role(node_file, ctx.role, |package| ctx.runtime_includes(package))
}
