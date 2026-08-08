use std::path::Path;

use crate::verify::{dedup_steps, CargoTestTarget, EvidencePolicy, LibtestTarget, VerifyTier};

use super::test_inventory::repository_test_inventory;

#[derive(Clone, Debug, Eq, PartialEq)]
struct RequiredTest {
    package: &'static str,
    target: CargoTestTarget,
    name: &'static str,
}

#[test]
fn verification_required_tests_resolve_to_workspace_tests() {
    let root = crate::workspace_root().expect("find workspace root");
    let tests = repository_test_inventory(&root).expect("inventory workspace tests");
    let (declaration_count, required) = required_test_inventory();

    assert!(
        declaration_count > 0,
        "verification declares no required libtest names"
    );

    let unresolved = required
        .iter()
        .filter(|required| !required_test_resolves(&root, required, &tests))
        .map(required_test_label)
        .collect::<Vec<_>>();
    assert!(
        unresolved.is_empty(),
        "verification required tests resolve to no workspace test:\n{}",
        unresolved.join("\n")
    );

    println!(
        "required test inventory: {declaration_count} declarations, {} unique requirements, {} workspace #[test] functions",
        required.len(),
        tests.len(),
    );
}

fn required_test_inventory() -> (usize, Vec<RequiredTest>) {
    let mut required = Vec::new();
    let steps = VerifyTier::ALL
        .iter()
        .flat_map(|tier| tier.steps())
        .collect();
    for step in dedup_steps(steps) {
        if let Some(target) = libtest_target(&step.evidence_policy) {
            collect_required_tests(target, &mut required);
        }
    }
    let declaration_count = required.len();
    required.sort_by_key(required_test_label);
    required.dedup();
    (declaration_count, required)
}

fn libtest_target(policy: &EvidencePolicy) -> Option<&LibtestTarget> {
    match policy {
        EvidencePolicy::LibtestTarget(target) => Some(target),
        EvidencePolicy::RequiredCapability(required) => libtest_target(&required.oracle),
        _ => None,
    }
}

fn collect_required_tests(target: &LibtestTarget, required: &mut Vec<RequiredTest>) {
    for suite in &target.required_suites {
        for outcome in [
            suite.expectations.macos_aarch64.as_ref(),
            suite.expectations.linux_x86_64.as_ref(),
            suite.expectations.windows_x86_64.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            required.extend(
                outcome
                    .required_tests
                    .iter()
                    .copied()
                    .map(|name| RequiredTest {
                        package: suite.package,
                        target: suite.target,
                        name,
                    }),
            );
        }
    }
}

fn required_test_resolves(
    root: &Path,
    required: &RequiredTest,
    tests: &[(String, String)],
) -> bool {
    match required.target {
        CargoTestTarget::DocTests(_) => doctest_resolves(root, required),
        _ => tests.iter().any(|(path, name)| {
            package_relative_path(path, required.package)
                .is_some_and(|relative| target_test_matches(required, relative, name))
        }),
    }
}

fn package_relative_path<'a>(path: &'a str, package: &str) -> Option<&'a str> {
    path.strip_prefix("crates/")?
        .strip_prefix(package)?
        .strip_prefix('/')
}

fn target_test_matches(required: &RequiredTest, _path: &str, inventory_name: &str) -> bool {
    match required.target {
        CargoTestTarget::Default | CargoTestTarget::Lib => inventory_name == required.name,
        CargoTestTarget::Bin(target) => {
            inventory_name == required.name
                || strip_module_prefix(inventory_name, &format!("bin::{target}"))
                    == Some(required.name)
                || strip_module_prefix(inventory_name, "bin") == Some(required.name)
                || strip_module_prefix(inventory_name, "main") == Some(required.name)
        }
        CargoTestTarget::IntegrationTest(target) => {
            inventory_name == required.name
                || strip_module_prefix(inventory_name, target) == Some(required.name)
                || strip_module_prefix(inventory_name, &format!("{target}::main"))
                    == Some(required.name)
        }
        CargoTestTarget::DocTests(_) => false,
    }
}

fn strip_module_prefix<'a>(name: &'a str, module: &str) -> Option<&'a str> {
    name.strip_prefix(module)?.strip_prefix("::")
}

fn doctest_resolves(root: &Path, required: &RequiredTest) -> bool {
    let Some((path, suffix)) = required.name.split_once(" - ") else {
        return false;
    };
    let Some((item, line)) = suffix.rsplit_once(" (line ") else {
        return false;
    };
    let Some(line) = line
        .strip_suffix(')')
        .and_then(|line| line.parse::<usize>().ok())
    else {
        return false;
    };
    let Some(relative) = package_relative_path(path, required.package) else {
        return false;
    };
    if !relative.starts_with("src/") {
        return false;
    }
    let Ok(source) = std::fs::read_to_string(root.join(path)) else {
        return false;
    };
    let lines = source.lines().collect::<Vec<_>>();
    let Some(fence) = line.checked_sub(1).and_then(|index| lines.get(index)) else {
        return false;
    };
    let Some(function) = item.rsplit("::").next() else {
        return false;
    };
    fence.trim_start().starts_with("/// ```")
        && lines[line..]
            .iter()
            .any(|source_line| source_line.contains(&format!("fn {function}")))
}

fn required_test_label(required: &RequiredTest) -> String {
    format!(
        "{}:{}:{}",
        required.package,
        target_label(required.target),
        required.name
    )
}

fn target_label(target: CargoTestTarget) -> String {
    match target {
        CargoTestTarget::Default => "default".to_string(),
        CargoTestTarget::Lib => "lib".to_string(),
        CargoTestTarget::Bin(name) => format!("bin:{name}"),
        CargoTestTarget::IntegrationTest(name) => format!("test:{name}"),
        CargoTestTarget::DocTests(name) => format!("doc-tests:{name}"),
    }
}
