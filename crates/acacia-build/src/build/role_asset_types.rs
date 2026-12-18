//! Which asset types a build packs for its role.
//!
//! The catalog lists, per package, the asset types its runtime loads
//! (`EnginePackageSpec::asset_types`). A type is excluded for a role when some
//! package lists it and no package in the role's runtime set does. A type no
//! package lists is kept in every role.

use std::collections::{HashMap, HashSet};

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
}

impl RoleAssetTypes {
    pub(super) fn new(ctx: &BuildContext) -> Self {
        let mut listed_by: HashMap<&'static str, Vec<&'static str>> = HashMap::new();
        let mut in_role = HashSet::new();
        let mut enabled = HashSet::new();
        for spec in acacia_engine_packages::catalog() {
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
        }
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

/// Removes from `node_file` every component whose owning packages all stay
/// out of a dedicated server's runtime set, and returns their names. A client
/// build keeps every component: the project's package set is its runtime set.
pub(super) fn strip_components_outside_role(
    ctx: &BuildContext,
    components: &AuthoringComponents,
    node_file: &mut NodeFile,
) -> Vec<String> {
    if !ctx.role.is_server() {
        return Vec::new();
    }
    components.strip_components_outside(node_file, |package| ctx.runtime_includes(package))
}
