use super::*;
use crate::cargo_workspace::FeatureSelection;

/// Packages that features turn on where no edge names them. An edge that
/// keeps its target's default features on, or names features of its own,
/// compiles whatever those features turn on; a crate's own defaults do the
/// same wherever it builds. Both stay within the crate's reach
/// ([`crate_ownership_reach`]) like a hard edge. A host's own defaults are
/// exempt: the catalog generates them as every package, and its package
/// features are how a build leaves packages out.
///
/// Only what the features add counts. What a crate compiles with no
/// features at all comes from its hard edges, which
/// [`crate_ownership_mismatches`] judges where each one is.
pub(in crate::feature_sync) struct FeatureLeaks<'a> {
    workspace: &'a CargoWorkspace,
    owners: &'a BTreeMap<&'static str, Vec<&'static str>>,
    compiled: BTreeMap<(String, bool, Vec<String>), BTreeSet<String>>,
}

impl<'a> FeatureLeaks<'a> {
    pub(in crate::feature_sync) fn new(
        workspace: &'a CargoWorkspace,
        owners: &'a BTreeMap<&'static str, Vec<&'static str>>,
    ) -> Self {
        Self {
            workspace,
            owners,
            compiled: BTreeMap::new(),
        }
    }

    /// The edges of one dependency table of `crate_name` whose features turn
    /// on packages beyond its reach. An edge to a crate outside the reach is
    /// left to [`crate_ownership_mismatches`].
    pub(in crate::feature_sync) fn edge_mismatches(
        &mut self,
        crate_name: &str,
        table: &str,
        dependencies: &BTreeMap<String, CargoDependencyInfo>,
    ) -> Result<Vec<String>, CargoWorkspaceError> {
        let reach = crate_ownership_reach(crate_name, self.owners);
        let mut mismatches = Vec::new();
        for info in dependencies.values() {
            let Some(dependency) = self.workspace.edge_target(info) else {
                continue;
            };
            if info.optional || dependency == crate_name {
                continue;
            }
            let within = self
                .owners
                .get(dependency)
                .is_none_or(|owners| owners.iter().any(|owner| reach.contains(owner)));
            if !within {
                continue;
            }
            let leaked = self.leaked(dependency, info.default_features, &info.features, &reach)?;
            if leaked.is_empty() {
                continue;
            }
            let how = match (info.default_features, info.features.is_empty()) {
                (true, true) => "its default features".to_owned(),
                (true, false) => format!("its default features and {}", info.features.join(", ")),
                (false, _) => info.features.join(", "),
            };
            mismatches.push(format!(
                "{crate_name} [{table}] takes {dependency} with {how}, which turn on packages beyond {crate_name}'s reach: {}; set default-features = false on {dependency} and name only the features {crate_name} needs, or take those packages through a package feature",
                describe(&leaked)
            ));
        }
        Ok(mismatches)
    }

    /// `crate_name`'s own default features, when they turn on packages
    /// beyond its reach.
    pub(in crate::feature_sync) fn own_default_mismatches(
        &mut self,
        crate_name: &str,
    ) -> Result<Vec<String>, CargoWorkspaceError> {
        let reach = crate_ownership_reach(crate_name, self.owners);
        let leaked = self.leaked(crate_name, true, &[], &reach)?;
        if leaked.is_empty() {
            return Ok(Vec::new());
        }
        Ok(vec![format!(
            "{crate_name}'s default features turn on packages beyond its reach: {}; drop them from its default and let the hosts that select those packages turn them on",
            describe(&leaked)
        )])
    }

    /// The crates `crate_name` compiles with these features and not without
    /// any, that only packages outside `reach` own, by owning package.
    fn leaked(
        &mut self,
        crate_name: &str,
        default_features: bool,
        features: &[String],
        reach: &BTreeSet<&'static str>,
    ) -> Result<BTreeMap<&'static str, BTreeSet<String>>, CargoWorkspaceError> {
        let bare = self.compiled(crate_name, false, &[])?;
        let selected = self.compiled(crate_name, default_features, features)?;
        let mut leaked = BTreeMap::<&'static str, BTreeSet<String>>::new();
        for compiled in selected.difference(&bare) {
            let Some(target_owners) = self.owners.get(compiled.as_str()) else {
                continue;
            };
            if target_owners.iter().any(|owner| reach.contains(owner)) {
                continue;
            }
            for owner in target_owners {
                leaked.entry(owner).or_default().insert(compiled.clone());
            }
        }
        Ok(leaked)
    }

    fn compiled(
        &mut self,
        crate_name: &str,
        default_features: bool,
        features: &[String],
    ) -> Result<BTreeSet<String>, CargoWorkspaceError> {
        let key = (crate_name.to_owned(), default_features, features.to_vec());
        if let Some(compiled) = self.compiled.get(&key) {
            return Ok(compiled.clone());
        }
        let selection = FeatureSelection {
            default_features,
            all_features: false,
            features: features.to_vec(),
        };
        let compiled = self
            .workspace
            .compiled_crates(&[crate_name], &selection, false)?
            .into_keys()
            .collect::<BTreeSet<_>>();
        self.compiled.insert(key, compiled.clone());
        Ok(compiled)
    }
}

/// `acacia-audio (acacia-audio, acacia-audio-mixer), acacia-ui (...)`.
fn describe(leaked: &BTreeMap<&'static str, BTreeSet<String>>) -> String {
    leaked
        .iter()
        .map(|(package, crates)| {
            let crates = crates.iter().map(String::as_str).collect::<Vec<_>>();
            format!("{package} ({})", crates.join(", "))
        })
        .collect::<Vec<_>>()
        .join(", ")
}
