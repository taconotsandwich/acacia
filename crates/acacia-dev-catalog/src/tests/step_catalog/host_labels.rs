//! A step labelled `any` gives the same result on every host. A cargo step
//! earns the label by pinning a native `--target`, or by naming only packages
//! whose own sources, tests included, test no platform cfg that can tell two
//! hosts apart; the packages they depend on do not count. A device or adapter
//! probe ties the result to the host, so an `any` step takes only tool
//! probes. It runs after only `any` steps, since a step that consumes a
//! host-built artifact depends on the host. A step that runs anywhere but
//! fails this is `per-host`, and one that builds for a wasm32 or
//! `aarch64-unknown-none` target is `web` or `no-std`. Some steps are labelled
//! by hand: those that run no cargo command, and the acacia-net steps, which
//! are `per-host` because they use the host's OS sockets.

use super::*;

/// The probes that look for a tool, which behaves the same on every host.
const TOOL_PROBES: &[&str] = &["qemu"];

/// The target prefixes of the platforms that have labels of their own.
const PLATFORM_TARGETS: &[(&str, &str)] = &[("wasm32-", "web"), ("aarch64-unknown-none", "no-std")];

/// Why an `any` or `any-dev-only-host` step's result can depend on its host,
/// given each package's first platform cfg, or `None` when it cannot.
fn host_dependence(step: &CatalogStep, cfgs: &BTreeMap<String, String>) -> Option<String> {
    if let Some(probe) = step.probes.iter().find(|probe| !TOOL_PROBES.contains(&probe.as_str())) {
        return Some(format!("probe `{probe}` looks for a device"));
    }
    if let Some(resource) = step.resources.iter().find(|resource| {
        matches!(
            resource.as_str(),
            "gpu" | "audio-device" | "target-device" | "ui-session"
        )
    }) {
        return Some(format!("resource `{resource}` requires a host device or session"));
    }
    if step.needs.iter().any(|need| need == "chrome-for-testing") {
        return Some("needs `chrome-for-testing`, which drives a host browser".to_owned());
    }
    if step.program() != "cargo" {
        return None;
    }
    let args = step.args();
    let cargo = args.split(|arg| *arg == "--").next().unwrap_or_default();
    let target = cargo
        .iter()
        .zip(cargo.iter().skip(1))
        .find_map(|(flag, target)| (*flag == "--target").then_some(*target))
        .or_else(|| cargo.iter().find_map(|arg| arg.strip_prefix("--target=")));
    if let Some(target) = target {
        return PLATFORM_TARGETS
            .iter()
            .find(|(prefix, _)| target.starts_with(prefix))
            .map(|(_, label)| format!("pins `--target {target}`, a `{label}` target"));
    }
    let packages = selected_packages(cargo);
    if packages.is_empty() {
        return Some("names no package and pins no --target".to_owned());
    }
    let found = packages
        .iter()
        .filter_map(|package| cfgs.get(*package).map(|cfg| format!("{package} {cfg}")))
        .collect::<Vec<_>>();
    (!found.is_empty()).then(|| found.join("; "))
}

fn selected_packages<'a>(cargo: &[&'a str]) -> Vec<&'a str> {
    cargo
        .iter()
        .zip(cargo.iter().skip(1))
        .filter(|&(flag, _)| matches!(*flag, "-p" | "--package"))
        .map(|(_, package)| *package)
        .chain(cargo.iter().filter_map(|arg| arg.strip_prefix("--package=")))
        .collect()
}

#[test]
fn named_steps_for_development_crates_require_a_development_host() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let inventory = CargoInventory::workspace(&root).unwrap();
    let mut findings = Vec::new();
    for step in named_steps(&root).unwrap() {
        if !matches!(step.host.as_str(), "any" | "per-host") {
            continue;
        }
        let args = step.args();
        let cargo = args.split(|arg| *arg == "--").next().unwrap_or_default();
        let selected = if step.program() == "cargo" {
            selected_packages(cargo)
        } else {
            Vec::new()
        };
        for package in selected
            .into_iter()
            .chain(step.packages.iter().map(String::as_str))
            .filter(|package| inventory.packages.contains_key(*package))
        {
            if !crate::cargo_hack::platforms::supports_windows(package).unwrap() {
                findings.push(format!("{}: {package}", step.id));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "steps for unsupported Windows crates need a development host:\n{}",
        findings.join("\n")
    );
}

/// Why an `any` or `any-dev-only-host` step's result depends on a step it runs
/// after, given each step's host: a step outside the matching `any*` set
/// builds or checks for a particular host.
fn producer_dependence(step: &CatalogStep, hosts: &BTreeMap<&str, &str>) -> Option<String> {
    step.dependencies.iter().find_map(|id| {
        let host = hosts[id.as_str()];
        let allowed = if step.host == "any-dev-only-host" {
            matches!(host, "any" | "any-dev-only-host")
        } else {
            host == "any"
        };
        (!allowed).then(|| format!("runs after `{id}`, a `{host}` step"))
    })
}

#[test]
fn every_any_step_gives_the_same_result_on_every_host() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let tree = crate::source_modules::workspace_tree(&root).unwrap();
    let cfgs = crate::platform_cfgs::platform_cfgs(&root, &tree).unwrap();
    let steps = live_catalog_steps();
    let hosts = steps
        .iter()
        .map(|step| (step.id.as_str(), step.host.as_str()))
        .collect::<BTreeMap<_, _>>();
    let findings = steps
        .iter()
        .filter(|step| step.host == "any")
        .filter_map(|step| {
            host_dependence(step, &cfgs)
                .or_else(|| producer_dependence(step, &hosts))
                .map(|why| format!("{}: {why}", step.id))
        })
        .collect::<Vec<_>>();
    assert!(
        findings.is_empty(),
        "`any` steps whose result depends on the host; label them `per-host`, `web` or `no-std`:\n{}",
        findings.join("\n")
    );
}

#[test]
fn every_any_dev_only_host_step_gives_the_same_result_on_every_dev_host() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let tree = crate::source_modules::workspace_tree(&root).unwrap();
    let cfgs = crate::platform_cfgs::platform_cfgs(&root, &tree).unwrap();
    let steps = live_catalog_steps();
    let hosts = steps
        .iter()
        .map(|step| (step.id.as_str(), step.host.as_str()))
        .collect::<BTreeMap<_, _>>();
    let any_dev_steps = steps
        .iter()
        .filter(|step| step.host == "any-dev-only-host")
        .collect::<Vec<_>>();
    assert!(
        !any_dev_steps.is_empty(),
        "expected at least one `any-dev-only-host` step"
    );
    let findings = any_dev_steps
        .into_iter()
        .filter_map(|step| {
            host_dependence(step, &cfgs)
                .or_else(|| producer_dependence(step, &hosts))
                .map(|why| format!("{}: {why}", step.id))
        })
        .collect::<Vec<_>>();
    assert!(
        findings.is_empty(),
        "`any-dev-only-host` steps whose result depends on the host; \
         label them `dev-only-host`, `web` or `no-std`:\n{}",
        findings.join("\n")
    );
}

#[test]
fn a_step_is_per_host_when_a_package_it_names_tests_a_platform_cfg() {
    let cfgs = BTreeMap::from([("fixture-winit".to_owned(), "tests `cfg(unix)`".to_owned())]);
    let step = catalog_step(
        "fixture.winit",
        Some("libtest"),
        &["cargo", "test", "-p", "fixture-ecs", "--package", "fixture-winit"],
    );
    assert_eq!(
        host_dependence(&step, &cfgs).as_deref(),
        Some("fixture-winit tests `cfg(unix)`")
    );
    let step = catalog_step("fixture.ecs", None, &["cargo", "test", "-p", "fixture-ecs"]);
    assert_eq!(host_dependence(&step, &cfgs), None);
    let step = catalog_step("fixture.all", None, &["cargo", "test", "--workspace"]);
    assert!(host_dependence(&step, &cfgs).is_some());
}

#[test]
fn a_pinned_target_or_a_tool_probe_keeps_a_step_any() {
    let cfgs = BTreeMap::from([("fixture-winit".to_owned(), "tests `cfg(unix)`".to_owned())]);
    let mut step = catalog_step(
        "fixture.pinned",
        None,
        &[
            "cargo",
            "check",
            "-p",
            "fixture-winit",
            "--target=x86_64-pc-windows-msvc",
        ],
    );
    assert_eq!(host_dependence(&step, &cfgs), None);
    step.probes = vec!["qemu".to_owned()];
    assert_eq!(host_dependence(&step, &cfgs), None);
    step.probes.push("gpu-adapter-any".to_owned());
    assert_eq!(
        host_dependence(&step, &cfgs).as_deref(),
        Some("probe `gpu-adapter-any` looks for a device")
    );
    let step = catalog_step(
        "fixture.after",
        None,
        &[
            "cargo",
            "run",
            "-p",
            "fixture-winit",
            "--",
            "--target",
            "x86_64-pc-windows-msvc",
        ],
    );
    assert!(host_dependence(&step, &cfgs).is_some());
}

#[test]
fn an_any_step_runs_after_only_any_steps() {
    let hosts = BTreeMap::from([("fixture.ecs", "any"), ("fixture.ffi", "per-host")]);
    let mut step = catalog_step("fixture.dotnet", None, &["dotnet", "test"]);
    step.dependencies = vec!["fixture.ecs".to_owned()];
    assert_eq!(producer_dependence(&step, &hosts), None);
    step.dependencies.push("fixture.ffi".to_owned());
    assert_eq!(
        producer_dependence(&step, &hosts).as_deref(),
        Some("runs after `fixture.ffi`, a `per-host` step")
    );
}

#[test]
fn a_web_or_no_std_target_pin_takes_its_own_label() {
    let cfgs = BTreeMap::new();
    let step = catalog_step(
        "fixture.wasm",
        None,
        &[
            "cargo",
            "check",
            "-p",
            "fixture-ecs",
            "--target",
            "wasm32-unknown-unknown",
        ],
    );
    assert_eq!(
        host_dependence(&step, &cfgs).as_deref(),
        Some("pins `--target wasm32-unknown-unknown`, a `web` target")
    );
    let step = catalog_step(
        "fixture.bare",
        None,
        &["cargo", "check", "-p", "fixture-ecs", "--target=aarch64-unknown-none"],
    );
    assert_eq!(
        host_dependence(&step, &cfgs).as_deref(),
        Some("pins `--target aarch64-unknown-none`, a `no-std` target")
    );
}

#[test]
fn any_dev_only_host_allows_matching_producers_and_rejects_devices_and_browsers() {
    let cfgs = BTreeMap::new();
    let mut step = catalog_step("fixture.dev", None, &["cargo", "test", "-p", "fixture-dev"]);
    step.host = "any-dev-only-host".to_owned();
    assert_eq!(host_dependence(&step, &cfgs), None);

    for resource in ["gpu", "audio-device"] {
        let mut with_res = step.clone();
        with_res.resources = vec![resource.to_owned()];
        assert_eq!(
            host_dependence(&with_res, &cfgs).as_deref(),
            Some(format!("resource `{resource}` requires a host device or session").as_str())
        );
    }

    let mut with_browser = step.clone();
    with_browser.needs = vec!["chrome-for-testing".to_owned()];
    assert_eq!(
        host_dependence(&with_browser, &cfgs).as_deref(),
        Some("needs `chrome-for-testing`, which drives a host browser")
    );

    let hosts = BTreeMap::from([
        ("fixture.any", "any"),
        ("fixture.any_dev", "any-dev-only-host"),
        ("fixture.dev_only", "dev-only-host"),
        ("fixture.per_host", "per-host"),
    ]);
    step.dependencies = vec!["fixture.any".to_owned(), "fixture.any_dev".to_owned()];
    assert_eq!(producer_dependence(&step, &hosts), None);

    step.dependencies = vec!["fixture.dev_only".to_owned()];
    assert_eq!(
        producer_dependence(&step, &hosts).as_deref(),
        Some("runs after `fixture.dev_only`, a `dev-only-host` step")
    );
    step.dependencies = vec!["fixture.per_host".to_owned()];
    assert_eq!(
        producer_dependence(&step, &hosts).as_deref(),
        Some("runs after `fixture.per_host`, a `per-host` step")
    );
}
