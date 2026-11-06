use std::collections::{BTreeSet, HashSet};

use crate::catalog::EnginePackageKind;
use crate::catalog::package_spec;

pub const REQUIRED_ENGINE_PACKAGE: &str = "acacia-core";
pub const EDITOR_CORE_PACKAGE: &str = "acacia-editor";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageResolutionContext {
    Project,
    EditorBuild,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ResolvedEnginePackages {
    requested: Vec<String>,
    enabled: Vec<String>,
}

impl ResolvedEnginePackages {
    pub fn requested(&self) -> &[String] {
        &self.requested
    }

    pub fn enabled(&self) -> &[String] {
        &self.enabled
    }

    pub fn contains(&self, id: &str) -> bool {
        self.enabled.iter().any(|enabled| enabled == id)
    }

    pub fn requested_roots_for(&self, id: &str) -> Vec<&str> {
        if package_spec(id).is_none() || !self.contains(id) {
            return Vec::new();
        }

        self.requested
            .iter()
            .filter_map(|root| {
                let mut pending = vec![root.as_str()];
                let mut visited = HashSet::new();
                while let Some(package) = pending.pop() {
                    if !visited.insert(package) {
                        continue;
                    }
                    if package == id {
                        return Some(root.as_str());
                    }
                    let spec = package_spec(package)
                        .expect("resolved engine package requirements come from the catalog");
                    pending.extend(spec.requires.iter().copied());
                }
                None
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnginePackageError {
    #[error("unknown engine package '{0}'")]
    Unknown(String),

    #[error("duplicate engine package '{0}'")]
    Duplicate(String),

    #[error("required engine package '{0}' must not be listed in [engine.packages].enabled")]
    RequiredListed(String),

    #[error("engine package dependency cycle at '{0}'")]
    Cycle(String),
}

pub fn resolve_engine_packages<I, S>(
    enabled: I,
) -> Result<ResolvedEnginePackages, EnginePackageError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    resolve_engine_packages_for_context(PackageResolutionContext::Project, enabled)
}

pub fn resolve_editor_engine_packages<I, S>(
    enabled: I,
) -> Result<ResolvedEnginePackages, EnginePackageError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    resolve_engine_packages_for_context(PackageResolutionContext::EditorBuild, enabled)
}

pub fn resolve_engine_packages_for_context<I, S>(
    context: PackageResolutionContext,
    enabled: I,
) -> Result<ResolvedEnginePackages, EnginePackageError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut requested = Vec::new();
    let mut seen_requested = HashSet::new();
    for id in enabled {
        let id = id.as_ref().trim();
        if id.is_empty() {
            continue;
        }
        let Some(spec) = package_spec(id) else {
            return Err(EnginePackageError::Unknown(id.to_string()));
        };
        if spec.kind == EnginePackageKind::Required {
            return Err(EnginePackageError::RequiredListed(id.to_string()));
        }
        if !seen_requested.insert(id.to_string()) {
            return Err(EnginePackageError::Duplicate(id.to_string()));
        }
        requested.push(id.to_string());
    }

    let mut enabled_set = BTreeSet::new();
    for root in context.required_roots() {
        enable_package(root, &mut enabled_set, &mut Vec::new())?;
    }
    for id in &requested {
        enable_package(id, &mut enabled_set, &mut Vec::new())?;
    }

    Ok(ResolvedEnginePackages {
        requested,
        enabled: enabled_set.into_iter().collect(),
    })
}

impl PackageResolutionContext {
    fn required_roots(self) -> &'static [&'static str] {
        match self {
            Self::Project => &[REQUIRED_ENGINE_PACKAGE],
            Self::EditorBuild => &[REQUIRED_ENGINE_PACKAGE],
        }
    }
}

fn enable_package(
    id: &str,
    enabled: &mut BTreeSet<String>,
    stack: &mut Vec<String>,
) -> Result<(), EnginePackageError> {
    let Some(spec) = package_spec(id) else {
        return Err(EnginePackageError::Unknown(id.to_string()));
    };
    if stack.iter().any(|entry| entry == id) {
        return Err(EnginePackageError::Cycle(id.to_string()));
    }
    if enabled.contains(id) {
        return Ok(());
    }
    stack.push(id.to_string());
    for dep in spec.requires {
        enable_package(dep, enabled, stack)?;
    }
    stack.pop();
    enabled.insert(spec.id.to_string());
    Ok(())
}
