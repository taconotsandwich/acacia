use crate::cargo_workspace::FeatureSelection;
use crate::{CargoFeatureContext, EditorBuildPlan, cargo_features_for_packages};

use super::*;

pub(crate) fn editor_build_profile_contract_report(root: &Path) -> Result<EnginePackageContextReport, String> {
    let profile_root = editor_build_profile_root(root);
    let mut mismatches = Vec::new();
    let workspace = CargoWorkspace::read(root)?;
    let owners = crate_ownership_map();
    let mut context_crates = Vec::with_capacity(ENGINE_PACKAGE_FEATURE_CONTEXTS.len());
    for context in ENGINE_PACKAGE_FEATURE_CONTEXTS {
        let Some((crate_name, manifest)) = workspace.member_at(&root.join(context.manifest)) else {
            mismatches.push(format!("{} is not a workspace member", context.manifest));
            continue;
        };
        context_crates.push((context, crate_name, manifest));
    }

    let profiles = list_editor_build_profiles(&profile_root).map_err(|err| err.to_string())?;
    for profile in profiles {
        let plan = resolve_editor_build_plan(&profile_root, &profile.id)?;
        let expected_features = editor_cargo_features_for_packages(&plan.packages);
        let shell_features = generated_cargo_features_for_context(CargoFeatureContext::EditorApp)
            .into_iter()
            .map(|feature| feature.name)
            .collect::<BTreeSet<_>>();
        for feature in &expected_features {
            if !shell_features.contains(feature) {
                mismatches.push(format!(
                    "profile {} selects undeclared editor-app feature {feature}",
                    profile.id
                ));
            }
        }
        if plan.manifest.enabled.as_slice() != plan.packages.enabled() {
            mismatches.push(format!(
                "profile {} manifest enabled package list does not match resolver output",
                profile.id
            ));
        }
        if plan.manifest.requested.as_slice() != plan.packages.requested() {
            mismatches.push(format!(
                "profile {} manifest requested package list does not match resolver output",
                profile.id
            ));
        }
        if plan.manifest.managed_defines != managed_engine_package_defines(&plan.packages) {
            mismatches.push(format!(
                "profile {} manifest managed defines do not match enabled packages",
                profile.id
            ));
        }
        if plan.manifest.catalog_hash != catalog_hash() {
            mismatches.push(format!(
                "profile {} manifest catalog hash does not match current catalog",
                profile.id
            ));
        }
        check_profile_context_scoping(
            &format!("profile {}", profile.id),
            &plan,
            &workspace,
            &owners,
            &context_crates,
            &mut mismatches,
        )?;
    }

    for selection in [
        "acacia-ui",
        "acacia-rendering2d,acacia-ui",
        "acacia-rendering3d,acacia-animation3d",
        "acacia-tilemap",
        "acacia-tilemap3d",
        "acacia-rendering2d",
        "acacia-rendering3d",
        "acacia-navigation2d",
        "acacia-navigation3d",
        "acacia-import-gltf",
        "acacia-import-fbx,acacia-animation3d",
        "acacia-import-obj",
        "acacia-video",
    ] {
        let plan = resolve_editor_build_plan(&profile_root, selection)?;
        if plan.manifest.managed_defines != managed_engine_package_defines(&plan.packages) {
            mismatches.push(format!(
                "custom selection {selection} managed defines do not match enabled packages"
            ));
        }
        check_profile_context_scoping(
            &format!("custom selection {selection}"),
            &plan,
            &workspace,
            &owners,
            &context_crates,
            &mut mismatches,
        )?;
    }

    Ok(EnginePackageContextReport {
        name: "editor-build-profiles",
        manifest: profile_root,
        mismatches,
    })
}

fn check_profile_context_scoping(
    label: &str,
    plan: &EditorBuildPlan,
    workspace: &CargoWorkspace,
    owners: &BTreeMap<&'static str, Vec<&'static str>>,
    context_crates: &[(
        &crate::feature_sync::EnginePackageFeatureContext,
        &str,
        &CargoManifestInfo,
    )],
    mismatches: &mut Vec<String>,
) -> Result<(), String> {
    let enabled: BTreeSet<&str> = plan.packages.enabled().iter().map(String::as_str).collect();
    for &(context, crate_name, manifest) in context_crates {
        let is_editor_host = matches!(
            context.context,
            CargoFeatureContext::EditorApp | CargoFeatureContext::EditorCli | CargoFeatureContext::PlayChild
        );
        if is_editor_host && !enabled.contains("acacia-editor") {
            continue;
        }
        let features = cargo_features_for_packages(context.context, &plan.packages);
        for feature in &features {
            if !manifest.features.contains_key(feature) {
                mismatches.push(format!(
                    "{label}: context {} ({crate_name}) is missing feature {feature}",
                    context.name
                ));
            }
        }
        let mut selected_features = features;
        if context.context == CargoFeatureContext::PlayChild {
            selected_features.extend(["play-backend", "gamepad", "input-maps", "node-references"].map(str::to_owned));
        }
        let compiled = workspace.compiled_crates(
            &[crate_name],
            &FeatureSelection {
                default_features: false,
                all_features: false,
                features: selected_features,
            },
            false,
        )?;
        let mut reach = crate_ownership_reach(crate_name, owners);
        if context.context == CargoFeatureContext::Acceptance {
            for compiled_crate in compiled.keys() {
                extend_reach_of_editor_crate(compiled_crate, &mut reach);
            }
        }
        let mut allowed = enabled.clone();
        allowed.extend(reach.iter().copied());
        let mut leaked_packages = BTreeSet::new();
        for compiled_crate in compiled.keys() {
            let Some(crate_owners) = owners.get(compiled_crate.as_str()) else {
                continue;
            };
            if !crate_owners.iter().any(|owner| allowed.contains(owner)) {
                leaked_packages.extend(crate_owners.iter().copied());
            }
        }
        if !leaked_packages.is_empty() {
            mismatches.push(format!(
                "{label}: context {} ({crate_name}) leaked unexpected packages {:?}",
                context.name,
                leaked_packages.into_iter().collect::<Vec<_>>()
            ));
        }
    }
    Ok(())
}

pub(crate) fn managed_define_contract_report(root: &Path) -> Result<EnginePackageContextReport, String> {
    let mut mismatches = Vec::new();
    let full = resolve_editor_build_plan(&editor_build_profile_root(root), "full")?;
    let defines = full.manifest.managed_defines.split(';').collect::<BTreeSet<_>>();
    if !defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED") {
        mismatches.push("managed defines must include ACACIA_ENGINE_PACKAGE_FILTERED".to_string());
    }
    for package in full.packages.enabled() {
        let define = managed_engine_package_define(package);
        if !defines.contains(define.as_str()) {
            mismatches.push(format!("full profile is missing managed define {define}"));
        }
    }

    for path in [
        "crates/acacia-dev-packages/src/engine_packages.rs",
        "crates/acacia-launcher/src/lib.rs",
        "crates/acacia-editor-host/src/project_packages.rs",
        "dotnet/Acacia/Engine/Acacia.Engine.csproj",
        "dotnet/Acacia/Editor/Acacia.Editor.csproj",
    ] {
        let full_path = root.join(path);
        let text = std::fs::read_to_string(&full_path).map_err(|err| format!("read {}: {err}", full_path.display()))?;
        if !text.contains("AcaciaEnginePackageDefines")
            && !text.contains("managed_defines")
            && !text.contains("managedDefines")
            && !text.contains("EditorPackageBuildManifest")
        {
            mismatches.push(format!("{path} is not wired to editor package managed defines"));
        }
    }

    Ok(EnginePackageContextReport {
        name: "managed-defines",
        manifest: root.join("crates/acacia-dev-packages/src/engine_packages.rs"),
        mismatches,
    })
}
