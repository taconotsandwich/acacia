//! A step labelled `any` gives the same result on every host. A cargo step
//! earns the label by pinning a native `--target`, or by naming only packages
//! whose own sources, tests included, test no platform cfg that can tell two
//! hosts apart; the packages they depend on do not count. A device or adapter
//! probe ties the result to the host, so an `any` step takes only a tool
//! probe. It runs after only `any` steps, since a step that consumes a
//! host-built artifact depends on the host. A step that runs anywhere but
//! fails this is `per-host`, and one that builds for a wasm32 or
//! `aarch64-unknown-none` target is `web` or `no-std`. Some steps are labelled
//! by hand: those that run no cargo command, and the acacia-net steps, which
//! are `per-host` because they use the host's OS sockets.

use syn::buffer::{Cursor, TokenBuffer};

use super::*;

/// The cfg options whose value depends on the platform a build is for.
const PLATFORM_CFGS: &[&str] = &[
    "target_os",
    "target_family",
    "target_arch",
    "target_vendor",
    "target_env",
    "unix",
    "windows",
];

/// The platform cfg atoms that name only targets no host is, so they cannot
/// tell two hosts apart.
const TARGET_ONLY_CFGS: &[(&str, &str)] = &[
    ("target_arch", "wasm32"),
    ("target_family", "wasm"),
    ("target_os", "none"),
    ("target_os", "unknown"),
];

/// The probes that look for a tool, which behaves the same on every host.
const TOOL_PROBES: &[&str] = &["qemu"];

/// The target prefixes of the platforms that have labels of their own.
const PLATFORM_TARGETS: &[(&str, &str)] = &[("wasm32-", "web"), ("aarch64-unknown-none", "no-std")];

/// Why an `any` step's result can depend on its host, given each package's
/// first platform cfg, or `None` when it cannot.
fn host_dependence(step: &CatalogStep, cfgs: &BTreeMap<String, String>) -> Option<String> {
    if let Some(probe) = step
        .probe
        .as_deref()
        .filter(|probe| !TOOL_PROBES.contains(probe))
    {
        return Some(format!("probe `{probe}` looks for a device"));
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
    let packages = cargo
        .iter()
        .zip(cargo.iter().skip(1))
        .filter(|&(flag, _)| matches!(*flag, "-p" | "--package"))
        .map(|(_, package)| *package)
        .chain(
            cargo
                .iter()
                .filter_map(|arg| arg.strip_prefix("--package=")),
        )
        .collect::<Vec<_>>();
    if packages.is_empty() {
        return Some("names no package and pins no --target".to_owned());
    }
    let found = packages
        .iter()
        .filter_map(|package| cfgs.get(*package).map(|cfg| format!("{package} {cfg}")))
        .collect::<Vec<_>>();
    (!found.is_empty()).then(|| found.join("; "))
}

/// Why an `any` step's result depends on a step it runs after, given each
/// step's host: a step that is not `any` builds its artifact for its host.
fn producer_dependence(step: &CatalogStep, hosts: &BTreeMap<&str, &str>) -> Option<String> {
    step.dependencies.iter().find_map(|id| {
        let host = hosts[id.as_str()];
        (host != "any").then(|| format!("runs after `{id}`, a `{host}` step"))
    })
}

/// Each workspace package whose own sources test a platform cfg, with the
/// first such cfg and the file that holds it.
fn platform_cfgs(root: &Path) -> BTreeMap<String, String> {
    let metadata = acacia_dev_support::workspace_metadata(root).unwrap();
    let packages = metadata
        .packages
        .iter()
        .filter(|package| metadata.workspace_members.contains(&package.id))
        .flat_map(|package| {
            package.targets.iter().map(|target| {
                let file = target.src_path.as_std_path().strip_prefix(root).unwrap();
                (file.to_path_buf(), package.name.to_string())
            })
        })
        .collect::<BTreeMap<_, _>>();
    let roots = crate::source_modules::workspace_roots(root).unwrap();
    let tree =
        crate::source_modules::walk(&roots, |path| std::fs::read_to_string(root.join(path)).ok());
    assert!(tree.errors.is_empty(), "{:?}", tree.errors);
    let file_cfgs = tree
        .reached
        .iter()
        .filter_map(|file| {
            let source = std::fs::read_to_string(root.join(file)).unwrap();
            platform_cfg(&source).map(|cfg| (file, cfg))
        })
        .collect::<BTreeMap<_, _>>();
    let mut cfgs = BTreeMap::new();
    for placement in &tree.placements {
        if let Some(cfg) = file_cfgs.get(&placement.file) {
            cfgs.entry(packages[&placement.root].clone())
                .or_insert_with(|| format!("tests `{cfg}` in {}", placement.file.display()));
        }
    }
    cfgs
}

/// The first `cfg(..)`, `cfg!(..)` or `cfg_attr(..)` in `source` whose
/// predicate names a platform cfg.
fn platform_cfg(source: &str) -> Option<String> {
    let tokens = TokenBuffer::new2(source.parse().ok()?);
    first_platform_cfg(tokens.begin())
}

fn first_platform_cfg(mut cursor: Cursor<'_>) -> Option<String> {
    while let Some((_, next)) = cursor.token_tree() {
        if let Some((ident, after)) = cursor.ident()
            && (ident == "cfg" || ident == "cfg_attr")
        {
            let after = after
                .punct()
                .filter(|(punct, _)| punct.as_char() == '!')
                .map_or(after, |(_, after)| after);
            if let Some((inside, ..)) = after.any_group()
                && names_platform(inside, ident == "cfg_attr")
            {
                return Some(format!("{ident}({})", inside.token_stream()));
            }
        }
        if let Some((inside, ..)) = cursor.any_group()
            && let Some(found) = first_platform_cfg(inside)
        {
            return Some(found);
        }
        cursor = next;
    }
    None
}

/// Whether a predicate names a platform cfg other than a target-only atom. A
/// `cfg_attr` predicate ends at its first comma, before the attributes it adds.
fn names_platform(mut cursor: Cursor<'_>, cfg_attr: bool) -> bool {
    while let Some((_, next)) = cursor.token_tree() {
        if cfg_attr
            && cursor
                .punct()
                .is_some_and(|(punct, _)| punct.as_char() == ',')
        {
            return false;
        }
        if let Some((ident, after)) = cursor.ident()
            && PLATFORM_CFGS.iter().any(|name| ident == name)
        {
            match after_target_only(&ident.to_string(), after) {
                Some(after) => {
                    cursor = after;
                    continue;
                }
                None => return true,
            }
        }
        if let Some((inside, ..)) = cursor.any_group()
            && names_platform(inside, false)
        {
            return true;
        }
        cursor = next;
    }
    false
}

/// The cursor past `= "<value>"` when that value makes `name` a target-only
/// atom.
fn after_target_only<'a>(name: &str, cursor: Cursor<'a>) -> Option<Cursor<'a>> {
    let (_, cursor) = cursor.punct().filter(|(punct, _)| punct.as_char() == '=')?;
    let (value, cursor) = cursor.literal()?;
    let value = value.to_string();
    TARGET_ONLY_CFGS
        .iter()
        .any(|(option, target)| *option == name && value == format!("\"{target}\""))
        .then_some(cursor)
}

#[test]
fn every_any_step_gives_the_same_result_on_every_host() {
    let cfgs = platform_cfgs(&acacia_dev_support::workspace_root().unwrap());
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
fn a_step_is_per_host_when_a_package_it_names_tests_a_platform_cfg() {
    let cfgs = BTreeMap::from([("fixture-winit".to_owned(), "tests `cfg(unix)`".to_owned())]);
    let step = catalog_step(
        "fixture.winit",
        Some("libtest"),
        &[
            "cargo",
            "test",
            "-p",
            "fixture-ecs",
            "--package",
            "fixture-winit",
        ],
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
    step.probe = Some("qemu".to_owned());
    assert_eq!(host_dependence(&step, &cfgs), None);
    step.probe = Some("gpu-adapter-any".to_owned());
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
        &[
            "cargo",
            "check",
            "-p",
            "fixture-ecs",
            "--target=aarch64-unknown-none",
        ],
    );
    assert_eq!(
        host_dependence(&step, &cfgs).as_deref(),
        Some("pins `--target aarch64-unknown-none`, a `no-std` target")
    );
}

#[test]
fn only_a_platform_predicate_counts() {
    assert!(
        platform_cfg("#[cfg(any(test, target_os = \"macos\"))] mod mac;")
            .is_some_and(|cfg| cfg.starts_with("cfg(") && cfg.contains("target_os"))
    );
    assert!(platform_cfg("fn f() -> bool { cfg!(windows) }").is_some());
    assert!(platform_cfg("#[cfg_attr(unix, path = \"unix.rs\")] mod sys;").is_some());
    assert!(platform_cfg("macro_rules! m { () => { #[cfg(unix)] fn f() {} } }").is_some());
    for source in [
        "#[cfg(any(target_arch = \"wasm32\", unix))] mod web;",
        "#[cfg(not(target_arch = \"aarch64\"))] mod native;",
        "#[cfg(target_family = \"unix\")] mod unix;",
    ] {
        assert!(platform_cfg(source).is_some(), "{source}");
    }
    for source in [
        "#[cfg(all(feature = \"parallel\", not(target_arch = \"wasm32\")))] mod parallel;",
        "#[cfg(any(target_family = \"wasm\", target_os = \"none\", target_os = \"unknown\"))] mod bare;",
        "#[cfg(test)] mod tests;",
        "#[cfg(feature = \"windows\")] mod feature;",
        "#[cfg_attr(test, allow(unix))] fn f() {}",
        "// cfg(unix)\nconst DOC: &str = \"cfg(windows)\";",
    ] {
        assert_eq!(platform_cfg(source), None, "{source}");
    }
}
