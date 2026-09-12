use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Target {
    Linux,
    Macos,
    Windows,
}

impl Target {
    pub(crate) fn triple(self) -> &'static str {
        match self {
            Self::Linux => "x86_64-unknown-linux-gnu",
            Self::Macos => "aarch64-apple-darwin",
            Self::Windows => "x86_64-pc-windows-gnu",
        }
    }
}

pub(crate) struct Package<'a> {
    pub(crate) name: &'a str,
    pub(crate) features: &'a BTreeMap<String, Vec<String>>,
    pub(crate) library: bool,
    pub(crate) editor: bool,
}

pub(crate) struct Check {
    pub(crate) target: Target,
    pub(crate) args: Vec<String>,
    pub(crate) mode: &'static str,
}

pub(crate) fn package_checks(package: &Package<'_>) -> Vec<Check> {
    [Target::Linux, Target::Macos, Target::Windows]
        .into_iter()
        .filter(|target| !package.editor || *target != Target::Windows)
        .map(|target| each_feature(package, target))
        .collect()
}

fn each_feature(package: &Package<'_>, target: Target) -> Check {
    let mut args = base_args(package, target);
    args.push("--each-feature".to_owned());
    let excluded = package
        .features
        .keys()
        .filter(|feature| {
            target == Target::Windows && windows_unsupported(package, feature, &mut BTreeSet::new())
        })
        .cloned()
        .collect::<Vec<_>>();
    if !excluded.is_empty() {
        args.extend(["--exclude-features".to_owned(), excluded.join(",")]);
    }
    // The runtime deliberately rejects the two native plugin products together.
    // This affects all-features only; both products still get individual checks.
    if package.name == "acacia-runtime" {
        args.push("--exclude-all-features".to_owned());
    }
    Check {
        target,
        args,
        mode: "each",
    }
}

fn base_args(package: &Package<'_>, target: Target) -> Vec<String> {
    [
        "hack",
        "check",
        "--offline",
        "--no-dev-deps",
        "-p",
        package.name,
        if package.library { "--lib" } else { "--bins" },
        "--target",
        target.triple(),
    ]
    .map(str::to_owned)
    .into()
}

fn windows_unsupported(package: &Package<'_>, feature: &str, seen: &mut BTreeSet<String>) -> bool {
    if !seen.insert(feature.to_owned()) {
        return false;
    }
    let leaf = feature.rsplit('/').next().unwrap_or(feature);
    if leaf == "authoring" || leaf.ends_with("-authoring") || leaf == "editor-host" {
        return true;
    }
    if (package.name == "acacia-cli" && matches!(feature, "editor" | "full"))
        || (matches!(package.name, "acacia-boot" | "acacia-boot-linkcheck") && feature == "desktop")
    {
        return true;
    }
    package.features.get(feature).is_some_and(|edges| {
        edges
            .iter()
            .any(|edge| windows_unsupported(package, edge, seen))
    })
}
