use super::*;

const DEFERRED_TARGET_LEDGER: &str = include_str!("deferred_targets.tsv");

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct CoverageTarget {
    package: String,
    target: ExecutingTarget,
    required_features: BTreeSet<String>,
    source_feature_gate: Option<FeaturePredicate>,
}

pub(super) fn validate_deferred_target_ledger(
    inventory: &CargoInventory,
    steps: &[Step],
) -> Vec<String> {
    validate_deferred_target_ledger_text(inventory, steps, DEFERRED_TARGET_LEDGER)
}

pub(super) fn validate_deferred_target_ledger_text(
    inventory: &CargoInventory,
    steps: &[Step],
    ledger: &str,
) -> Vec<String> {
    let expected = match parse_deferred_target_ledger(ledger) {
        Ok(entries) => entries,
        Err(error) => return vec![error],
    };
    let actual = target_omissions(inventory, steps)
        .into_iter()
        .collect::<BTreeSet<_>>();
    let expected_targets = expected.keys().cloned().collect::<BTreeSet<_>>();
    let mut errors = Vec::new();
    let unreviewed = actual
        .difference(&expected_targets)
        .cloned()
        .collect::<Vec<_>>();
    if !unreviewed.is_empty() {
        errors.push(format!(
            "unreviewed Cargo target omissions require exact evidence or a deferred-target rationale: {unreviewed:?}"
        ));
    }
    let stale = expected_targets
        .difference(&actual)
        .cloned()
        .collect::<Vec<_>>();
    if !stale.is_empty() {
        errors.push(format!(
            "deferred-target ledger contains targets that are no longer omitted: {stale:?}"
        ));
    }
    errors
}

fn parse_deferred_target_ledger(ledger: &str) -> Result<BTreeMap<String, String>, String> {
    let mut entries = BTreeMap::new();
    let mut previous: Option<&str> = None;
    for (index, line) in ledger.lines().enumerate() {
        let line_number = index + 1;
        if line.trim() != line || line.is_empty() {
            return Err(format!(
                "deferred-target ledger line {line_number} must be nonempty with no surrounding whitespace"
            ));
        }
        let Some((target, rationale)) = line.split_once('\t') else {
            return Err(format!(
                "deferred-target ledger line {line_number} must contain one tab-separated rationale"
            ));
        };
        if target.is_empty()
            || rationale.is_empty()
            || rationale.trim() != rationale
            || rationale.contains('\t')
        {
            return Err(format!(
                "deferred-target ledger line {line_number} must contain one target and one nonempty rationale"
            ));
        }
        if previous.is_some_and(|previous| previous >= target) {
            return Err(format!(
                "deferred-target ledger targets must be strictly sorted and unique at line {line_number}: `{target}`"
            ));
        }
        entries.insert(target.to_string(), rationale.to_string());
        previous = Some(target);
    }
    Ok(entries)
}

pub(super) fn target_omissions(inventory: &CargoInventory, steps: &[Step]) -> Vec<String> {
    let mut inventory_targets = BTreeSet::new();
    for (package_name, package) in &inventory.packages {
        for target in &package.targets {
            if let Some(identity) = target_identity(target) {
                inventory_targets.insert(CoverageTarget {
                    package: package_name.clone(),
                    target: identity,
                    required_features: target.required_features.clone(),
                    source_feature_gate: target.source_feature_gate.clone(),
                });
            }
            if target.kind == InventoryKind::Library && target.doctest {
                inventory_targets.insert(CoverageTarget {
                    package: package_name.clone(),
                    target: ExecutingTarget::DocTests(target.name.clone()),
                    required_features: target.required_features.clone(),
                    source_feature_gate: target.source_feature_gate.clone(),
                });
            }
        }
    }

    let mut covered = BTreeSet::new();
    for step in steps {
        if step.program != "cargo"
            || !crate::verify::evidence::is_test_command(step.program, &step.args)
            || (libtest_target(&step.evidence_policy).is_none()
                && !is_custom_harness(&step.evidence_policy))
        {
            continue;
        }
        let selection = if is_custom_harness(&step.evidence_policy) {
            custom_harness_command_selection(&step.args)
        } else {
            command_selection(&step.args)
        };
        let Ok(selection) = selection else {
            continue;
        };
        let package_names = selection
            .cargo
            .packages
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if package_names.len() != 1 {
            continue;
        }
        let package_name = *package_names.first().expect("one package");
        let Some(package) = inventory.packages.get(package_name) else {
            continue;
        };
        let Ok(enabled) = enabled_features(package_name, package, &selection.cargo) else {
            continue;
        };
        let targets = if selection.cargo.targets.is_empty() {
            default_executing_targets(package, &enabled, !selection.filter_before_harness)
                .into_iter()
                .collect()
        } else {
            explicitly_selected_targets(package, &enabled, &selection.cargo)
        };
        for target in targets {
            let metadata_target = package
                .targets
                .iter()
                .find(|metadata_target| target_matches(&target, metadata_target));
            covered.insert(CoverageTarget {
                package: package_name.to_string(),
                target,
                required_features: metadata_target
                    .map(|target| target.required_features.clone())
                    .unwrap_or_default(),
                source_feature_gate: metadata_target
                    .and_then(|target| target.source_feature_gate.clone()),
            });
        }
    }

    inventory_targets
        .difference(&covered)
        .map(coverage_target_label)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn target_matches(target: &ExecutingTarget, metadata_target: &InventoryTarget) -> bool {
    match target {
        ExecutingTarget::Library => metadata_target.kind == InventoryKind::Library,
        ExecutingTarget::DocTests(name) => {
            metadata_target.kind == InventoryKind::Library && metadata_target.name == *name
        }
        ExecutingTarget::Binary(name) => {
            metadata_target.kind == InventoryKind::Binary && metadata_target.name == *name
        }
        ExecutingTarget::IntegrationTest(name) => {
            metadata_target.kind == InventoryKind::IntegrationTest && metadata_target.name == *name
        }
        ExecutingTarget::CustomHarness(name) => {
            metadata_target.kind == InventoryKind::CustomHarness && metadata_target.name == *name
        }
        ExecutingTarget::Example(name) => {
            metadata_target.kind == InventoryKind::Example && metadata_target.name == *name
        }
        ExecutingTarget::Bench(name) => {
            metadata_target.kind == InventoryKind::Bench && metadata_target.name == *name
        }
        ExecutingTarget::Unsupported(_) => false,
    }
}

fn coverage_target_label(target: &CoverageTarget) -> String {
    let feature_suffix = if target.required_features.is_empty() {
        String::new()
    } else {
        format!(
            " [required-features={}]",
            target
                .required_features
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    let source_suffix = target
        .source_feature_gate
        .as_ref()
        .map(|predicate| format!(" [source-cfg={}]", predicate.canonical()))
        .unwrap_or_default();
    format!(
        "{}:{}{feature_suffix}{source_suffix}",
        target.package,
        executing_target_label(&target.target)
    )
}

fn executing_target_label(target: &ExecutingTarget) -> String {
    match target {
        ExecutingTarget::Library => "lib".to_string(),
        ExecutingTarget::DocTests(name) => format!("doc:{name}"),
        ExecutingTarget::Binary(name) => format!("bin:{name}"),
        ExecutingTarget::IntegrationTest(name) => format!("test:{name}"),
        ExecutingTarget::CustomHarness(name) => format!("custom-test:{name}"),
        ExecutingTarget::Example(name) => format!("example:{name}"),
        ExecutingTarget::Bench(name) => format!("bench:{name}"),
        ExecutingTarget::Unsupported(kind) => format!("unsupported:{kind}"),
    }
}
