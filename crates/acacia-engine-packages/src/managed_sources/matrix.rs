use std::{collections::BTreeMap, path::Path};

use serde::Serialize;

use crate::{
    bundle_artifacts_for_packages, catalog, editor_build_profile_root, list_editor_build_profiles,
    managed_engine_package_defines, resolve_custom_editor_build_packages,
    resolve_editor_build_plan, BundleArtifact, EnginePackageKind,
};

use super::ManagedSourceCatalog;

#[derive(Clone, Debug, Serialize)]
pub struct ManagedProfileCase {
    pub id: String,
    pub selections: Vec<String>,
    pub packages: Vec<String>,
    pub defines: String,
    pub editor: bool,
}

pub fn profile_matrix(
    root: &Path,
    additional: &[String],
) -> Result<Vec<ManagedProfileCase>, String> {
    let profile_root = editor_build_profile_root(root);
    let mut selections = BTreeMap::<String, Vec<String>>::new();
    for profile in list_editor_build_profiles(&profile_root).map_err(|error| error.to_string())? {
        let plan = resolve_editor_build_plan(&profile_root, &profile.id)?;
        selections.insert(
            format!("profile-{}", profile.id),
            plan.packages.requested().to_vec(),
        );
    }
    for (index, selection) in additional.iter().enumerate() {
        let plan = resolve_editor_build_plan(&profile_root, selection)?;
        selections.insert(
            format!("selection-{index}-{}", plan.mode),
            plan.packages.requested().to_vec(),
        );
    }
    for package in catalog() {
        selections.insert(
            format!("package-{}", package.id),
            if package.kind == EnginePackageKind::Required {
                Vec::new()
            } else {
                vec![package.id.to_string()]
            },
        );
    }
    // Exercise joint activation of shared requirements as well as each package alone.
    let sources = ManagedSourceCatalog::load(root)?;
    for project in &sources.projects {
        for group in &project.groups {
            let owners = group
                .requirements
                .iter()
                .flatten()
                .cloned()
                .collect::<Vec<_>>();
            if owners.len() > 1 {
                selections.insert(format!("combined-{}", owners.join("-")), owners);
            }
        }
    }
    let mut cases = BTreeMap::<Vec<String>, ManagedProfileCase>::new();
    for (id, requested) in selections {
        let resolved = resolve_custom_editor_build_packages(&requested)
            .map_err(|error| format!("managed profile {id}: {error}"))?;
        let enabled = resolved.enabled().to_vec();
        if let Some(case) = cases.get_mut(&enabled) {
            case.selections.push(id);
        } else {
            cases.insert(
                enabled.clone(),
                ManagedProfileCase {
                    id: id.clone(),
                    selections: vec![id],
                    packages: enabled,
                    defines: managed_engine_package_defines(&resolved),
                    editor: bundle_artifacts_for_packages(&resolved)
                        .contains(&BundleArtifact::ManagedEditor),
                },
            );
        }
    }
    let mut cases = cases
        .into_values()
        .flat_map(|case| {
            if case.editor {
                let mut runtime = case.clone();
                runtime.id.push_str("-runtime");
                runtime.editor = false;
                vec![case, runtime]
            } else {
                vec![case]
            }
        })
        .collect::<Vec<_>>();
    cases.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(cases)
}
