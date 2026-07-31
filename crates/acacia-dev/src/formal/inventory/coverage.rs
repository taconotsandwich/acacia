use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{
    CatalogProjection, CoverageMapping, EvidenceDefinitionId, WorkspaceSubject,
};

use crate::verify::{
    custom_harness_command_selection, CargoInventory, CargoTargetSelector, CargoTestTarget,
    EvidencePolicy, InventoryKind, InventoryTarget, LibtestSuite, LibtestTarget, Step,
};

use super::{
    doctest_subject,
    reachability::{cargo_args, exact_cargo_package},
    target_subject,
};

pub(super) fn coverage_mappings(
    projection: &CatalogProjection,
    steps: &[Step],
    targets: &CargoInventory,
) -> Result<Vec<CoverageMapping>, String> {
    let mut mappings = BTreeMap::<WorkspaceSubject, BTreeSet<EvidenceDefinitionId>>::new();
    for step in steps {
        let Some(projected) = projection.verifier_step(step.id.as_str()) else {
            continue;
        };
        let mut subjects = BTreeSet::new();
        collect_policy_subjects(&step.evidence_policy, step, targets, &mut subjects)?;
        for subject in subjects {
            mappings
                .entry(subject)
                .or_default()
                .extend(projected.evidence_ids.iter().cloned());
        }
    }
    Ok(mappings
        .into_iter()
        .map(|(subject, evidence)| CoverageMapping::new(subject, evidence.into_iter().collect()))
        .collect())
}

fn collect_policy_subjects(
    policy: &EvidencePolicy,
    step: &Step,
    targets: &CargoInventory,
    subjects: &mut BTreeSet<WorkspaceSubject>,
) -> Result<(), String> {
    match policy {
        EvidencePolicy::LibtestTarget(target) => {
            collect_libtest_subjects(target, step, targets, subjects)?;
        }
        EvidencePolicy::AcceptanceArtifact(_) => {
            collect_custom_harness_subjects(step, targets, subjects)?;
        }
        EvidencePolicy::RequiredCapability(required) => {
            collect_policy_subjects(&required.oracle, step, targets, subjects)?;
        }
        EvidencePolicy::MaintenanceCommand
        | EvidencePolicy::CompileOnly
        | EvidencePolicy::DotnetTestTarget(_)
        | EvidencePolicy::AcceptanceCatalog(_)
        | EvidencePolicy::ArtifactInspection(_) => {}
    }
    Ok(())
}

fn collect_libtest_subjects(
    target: &LibtestTarget,
    step: &Step,
    targets: &CargoInventory,
    subjects: &mut BTreeSet<WorkspaceSubject>,
) -> Result<(), String> {
    let package = exact_required_package(step)?;
    if target.packages.as_slice() != [package.as_str()] {
        return Err(format!(
            "formal coverage for `{}` requires one exact policy package matching `{package}`, found {:?}",
            step.id.as_str(),
            target.packages
        ));
    }
    subjects.insert(
        WorkspaceSubject::crate_package(package.clone()).map_err(|error| error.to_string())?,
    );
    for suite in &target.required_suites {
        if suite.package != package {
            return Err(format!(
                "formal coverage for `{}` has suite package `{}` outside exact package `{package}`",
                step.id.as_str(),
                suite.package
            ));
        }
        let inventory_target = exact_suite_target(suite, targets)?;
        let subject = if matches!(suite.target, CargoTestTarget::DocTests(_)) {
            doctest_subject(suite.package, inventory_target)?
        } else {
            target_subject(suite.package, inventory_target)?
        };
        subjects.insert(subject);
    }
    Ok(())
}

fn exact_suite_target<'a>(
    suite: &LibtestSuite,
    targets: &'a CargoInventory,
) -> Result<&'a InventoryTarget, String> {
    let (kind, name, requires_doctests) = match suite.target {
        CargoTestTarget::Lib => (InventoryKind::Library, None, false),
        CargoTestTarget::Bin(name) => (InventoryKind::Binary, Some(name), false),
        CargoTestTarget::IntegrationTest(name) => {
            (InventoryKind::IntegrationTest, Some(name), false)
        }
        CargoTestTarget::DocTests(name) => (InventoryKind::Library, Some(name), true),
        CargoTestTarget::Default => {
            return Err(format!(
                "formal coverage requires target-exact suites; `{}` uses a default aggregate",
                suite.package
            ))
        }
    };
    let package = targets.packages.get(suite.package).ok_or_else(|| {
        format!(
            "formal coverage references unknown Cargo package `{}`",
            suite.package
        )
    })?;
    let matches = package
        .targets
        .iter()
        .filter(|target| target.kind == kind && name.is_none_or(|name| target.name == name))
        .collect::<Vec<_>>();
    let [target] = matches.as_slice() else {
        return Err(format!(
            "formal coverage resolves `{}` suite {:?} to {} Cargo targets, expected exactly one",
            suite.package,
            suite.target,
            matches.len()
        ));
    };
    if requires_doctests && !target.doctest {
        return Err(format!(
            "formal coverage resolves `{}` doctest suite to target `{}` with doctests disabled",
            suite.package, target.name
        ));
    }
    Ok(target)
}

fn collect_custom_harness_subjects(
    step: &Step,
    targets: &CargoInventory,
    subjects: &mut BTreeSet<WorkspaceSubject>,
) -> Result<(), String> {
    let package = exact_required_package(step)?;
    let cargo_args = cargo_args(&step.args);
    let selection = custom_harness_command_selection(cargo_args)?;
    let [CargoTargetSelector::IntegrationTest(name)] = selection.cargo.targets.as_slice() else {
        return Err(format!(
            "formal custom-harness coverage for `{}` requires one exact `--test` selector",
            step.id.as_str()
        ));
    };
    let inventory_package = targets.packages.get(&package).ok_or_else(|| {
        format!("formal custom-harness coverage references unknown package `{package}`")
    })?;
    let matches = inventory_package
        .targets
        .iter()
        .filter(|target| target.kind == InventoryKind::CustomHarness && target.name == *name)
        .collect::<Vec<_>>();
    let [target] = matches.as_slice() else {
        return Err(format!(
            "formal custom-harness coverage for `{}` resolves `{package}/{}` to {} targets, expected exactly one",
            step.id.as_str(),
            name,
            matches.len()
        ));
    };
    subjects.insert(target_subject(&package, target)?);
    subjects.insert(WorkspaceSubject::crate_package(package).map_err(|error| error.to_string())?);
    Ok(())
}

fn exact_required_package(step: &Step) -> Result<String, String> {
    exact_cargo_package(&step.args)?.ok_or_else(|| {
        format!(
            "formal coverage for `{}` requires one exact Cargo package",
            step.id.as_str()
        )
    })
}

#[cfg(test)]
mod tests {
    use crate::verify::{InventoryPackage, LibtestSelection};

    use super::*;

    fn target(kind: InventoryKind, doctest: bool) -> InventoryTarget {
        let uses_libtest_harness = !matches!(
            &kind,
            InventoryKind::CustomHarness
                | InventoryKind::CustomBuild
                | InventoryKind::Unsupported(_)
        );
        let target_kind = match &kind {
            InventoryKind::Library => "lib",
            InventoryKind::CustomHarness | InventoryKind::IntegrationTest => "test",
            InventoryKind::Binary => "bin",
            InventoryKind::Example => "example",
            InventoryKind::Bench => "bench",
            InventoryKind::CustomBuild => "custom-build",
            InventoryKind::Unsupported(_) => "unsupported",
        };
        InventoryTarget {
            name: "fixture".to_owned(),
            target_kind: target_kind.to_owned(),
            kind,
            required_features: BTreeSet::new(),
            source_feature_gate: None,
            tested_by_default: true,
            benched_by_default: false,
            uses_libtest_harness,
            doctest,
        }
    }

    fn fixture_inventory(doctest: bool) -> CargoInventory {
        CargoInventory {
            packages: BTreeMap::from([(
                "fixture".to_owned(),
                InventoryPackage {
                    features: BTreeMap::new(),
                    dependency_features: BTreeMap::new(),
                    dependency_available_features: BTreeMap::new(),
                    targets: vec![target(InventoryKind::Library, doctest)],
                },
            )]),
        }
    }

    fn subjects_for_suite(
        suite_target: CargoTestTarget,
        targets: &CargoInventory,
    ) -> BTreeSet<WorkspaceSubject> {
        let target = LibtestTarget {
            packages: vec!["fixture"],
            selection: LibtestSelection::new(None, false, false),
            required_suites: vec![LibtestSuite::new("fixture", suite_target, Vec::new(), 0)],
        };
        let step = Step::command(
            "fixture.coverage",
            "fixture coverage",
            "cargo",
            vec!["test", "-p", "fixture"],
        );
        let mut subjects = BTreeSet::new();
        collect_libtest_subjects(&target, &step, targets, &mut subjects).unwrap();
        subjects
    }

    #[test]
    fn unit_library_coverage_cannot_satisfy_doctest_coverage() {
        let targets = fixture_inventory(true);
        let library = target_subject("fixture", &targets.packages["fixture"].targets[0]).unwrap();
        let doctest = doctest_subject("fixture", &targets.packages["fixture"].targets[0]).unwrap();
        assert_ne!(library, doctest);
        let package = WorkspaceSubject::crate_package("fixture").unwrap();

        let library_subjects = subjects_for_suite(CargoTestTarget::Lib, &targets);
        assert_eq!(
            library_subjects,
            BTreeSet::from([package.clone(), library.clone()])
        );

        let doctest_subjects = subjects_for_suite(CargoTestTarget::DocTests("fixture"), &targets);
        assert_eq!(doctest_subjects, BTreeSet::from([package, doctest]));
    }

    #[test]
    fn doctest_coverage_rejects_a_library_with_doctests_disabled() {
        let targets = fixture_inventory(false);
        let suite = LibtestSuite::new(
            "fixture",
            CargoTestTarget::DocTests("fixture"),
            Vec::new(),
            0,
        );
        let error = exact_suite_target(&suite, &targets).unwrap_err();
        assert!(error.contains("doctests disabled"), "{error}");
    }

    #[test]
    fn libtest_coverage_cannot_relabel_a_custom_harness() {
        let targets = CargoInventory {
            packages: BTreeMap::from([(
                "fixture".to_owned(),
                InventoryPackage {
                    features: BTreeMap::new(),
                    dependency_features: BTreeMap::new(),
                    dependency_available_features: BTreeMap::new(),
                    targets: vec![target(InventoryKind::CustomHarness, false)],
                },
            )]),
        };
        let suite = LibtestSuite::new(
            "fixture",
            CargoTestTarget::IntegrationTest("fixture"),
            Vec::new(),
            0,
        );
        let error = exact_suite_target(&suite, &targets).unwrap_err();
        assert!(error.contains("0 Cargo targets"), "{error}");
    }

    #[test]
    fn coverage_attribution_rejects_workspace_and_source_substitution() {
        for args in [
            vec!["test", "-p", "fixture", "--exclude", "other"],
            vec![
                "test",
                "-p",
                "fixture",
                "--manifest-path",
                "other/Cargo.toml",
            ],
        ] {
            let step = Step::command("fixture.coverage", "fixture coverage", "cargo", args);
            assert!(exact_required_package(&step).is_err());
        }
    }

    #[test]
    fn custom_harness_coverage_uses_the_custom_argument_dialect() {
        let targets = CargoInventory {
            packages: BTreeMap::from([(
                "fixture".to_owned(),
                InventoryPackage {
                    features: BTreeMap::new(),
                    dependency_features: BTreeMap::new(),
                    dependency_available_features: BTreeMap::new(),
                    targets: vec![target(InventoryKind::CustomHarness, false)],
                },
            )]),
        };
        let step = Step::command(
            "fixture.custom",
            "fixture custom harness",
            "cargo",
            vec![
                "test", "-p", "fixture", "--test", "fixture", "--", "--tags", "@smoke",
            ],
        );
        let mut subjects = BTreeSet::new();

        collect_custom_harness_subjects(&step, &targets, &mut subjects).unwrap();

        assert_eq!(
            subjects,
            BTreeSet::from([
                WorkspaceSubject::crate_package("fixture").unwrap(),
                target_subject("fixture", &targets.packages["fixture"].targets[0]).unwrap(),
            ])
        );
    }
}
