use super::registry::BenchmarkSelection;
use std::{collections::BTreeMap, ffi::OsString, path::Path, process::Command};

pub(super) fn preflight(
    root: &Path,
    selection: &BenchmarkSelection,
) -> Result<BTreeMap<String, Option<String>>, String> {
    preflight_with(
        root,
        selection,
        std::env::consts::OS,
        std::env::consts::ARCH,
        |name| std::env::var_os(name),
        |program| {
            acacia_dev_support::require_tool_in_path(program)
                .map(drop)
                .map_err(|error| error.to_string())
        },
    )
}

fn preflight_with(
    root: &Path,
    selection: &BenchmarkSelection,
    host_os: &str,
    host_arch: &str,
    env_lookup: impl Fn(&str) -> Option<OsString>,
    tool_lookup: impl Fn(&str) -> Result<(), String>,
) -> Result<BTreeMap<String, Option<String>>, String> {
    let mut result = BTreeMap::new();
    let mut probes = BTreeMap::new();
    for target in &selection.targets {
        let unavailable = target.capabilities.iter().find_map(|name| {
            let capability = &selection.capabilities[name];
            ((!capability.platforms.is_empty() && !capability.platforms.iter().any(|os| os == host_os))
                || (!capability.architectures.is_empty()
                    && !capability.architectures.iter().any(|arch| arch == host_arch))
                || capability.environment.as_ref().is_some_and(|name| {
                    env_lookup(name)
                        .and_then(|value| value.into_string().ok())
                        .map(|text| text.trim().to_owned())
                        .filter(|text| !text.is_empty())
                        .is_none_or(|text| {
                            capability
                                .environment_format
                                .is_some_and(|format| !format.matches(&text))
                        })
                }))
            .then(|| name.clone())
        });
        if unavailable.is_some() {
            result.insert(target.id.clone(), unavailable);
            continue;
        }
        let missing_tool = target
            .tools
            .keys()
            .chain(
                target
                    .capabilities
                    .iter()
                    .flat_map(|name| selection.capabilities[name].tools.keys()),
            )
            .find_map(|program| {
                tool_lookup(program)
                    .err()
                    .map(|reason| format!("tool {program}: {reason}"))
            });
        if let Some(reason) = missing_tool {
            result.insert(target.id.clone(), Some(reason));
            continue;
        }
        let mut missing = None;
        for name in &target.capabilities {
            let Some(probe) = &selection.capabilities[name].probe else {
                continue;
            };
            if !probes.contains_key(probe) {
                let output = Command::new("cargo")
                    .current_dir(root)
                    .args(["run", "--locked", "--quiet", "-p", "acacia-dev-probe", "--", probe])
                    .output()
                    .map_err(|error| format!("{}: program cargo capability {probe}: {error}", target.id))?;
                match output.status.code() {
                    Some(0) => {
                        probes.insert(probe.clone(), true);
                    }
                    Some(77) => {
                        probes.insert(probe.clone(), false);
                    }
                    _ => {
                        return Err(format!(
                            "{}: program cargo capability {probe}: {}",
                            target.id,
                            String::from_utf8_lossy(&output.stderr)
                        ));
                    }
                }
            }
            if !probes[probe] {
                missing = Some(name.clone());
                break;
            }
        }
        result.insert(target.id.clone(), missing);
    }
    Ok(result)
}

pub(super) fn available_selection(
    selection: &BenchmarkSelection,
    availability: &BTreeMap<String, Option<String>>,
) -> BenchmarkSelection {
    BenchmarkSelection {
        targets: selection
            .targets
            .iter()
            .filter(|target| availability.get(&target.id).is_none_or(Option::is_none))
            .cloned()
            .collect(),
        capabilities: selection.capabilities.clone(),
        fixtures: selection.fixtures.clone(),
    }
}

#[cfg(test)]
#[path = "../tests/bench/capabilities.rs"]
mod tests;
