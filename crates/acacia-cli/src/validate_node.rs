use std::path::{Path, PathBuf};

use crate::error::CliError;
use crate::manifest::ProjectManifest;

pub(crate) struct NodeValidator {
    #[cfg(feature = "build")]
    inner: acacia_build::NodeComponentValidator,
    #[cfg(not(feature = "build"))]
    registry: acacia_node::NodeComponentRegistry,
}

impl NodeValidator {
    pub(crate) fn new() -> Self {
        #[cfg(feature = "build")]
        {
            Self {
                inner: acacia_build::NodeComponentValidator::new(),
            }
        }
        #[cfg(not(feature = "build"))]
        {
            let mut registry = acacia_node::NodeComponentRegistry::new();
            acacia_node::register_render_layers_node_descriptor(&mut registry);
            acacia_node::register_tags_descriptor(&mut registry);
            acacia_node::register_node_role_descriptor(&mut registry);
            Self { registry }
        }
    }

    pub(crate) fn validate_compiled_packages(&self, enabled_packages: &[String]) -> Result<(), CliError> {
        #[cfg(feature = "build")]
        {
            self.inner
                .validate_compiled_packages(enabled_packages)
                .map_err(Into::into)
        }
        #[cfg(not(feature = "build"))]
        {
            let _ = enabled_packages;
            Ok(())
        }
    }

    pub(crate) fn validate_file_issues(
        &self,
        path: &Path,
        path_label: Option<&str>,
        project_root: Option<&Path>,
        enabled_packages: Option<&[String]>,
    ) -> Result<Vec<String>, CliError> {
        let source = std::fs::read_to_string(path)?;
        let path = path.display().to_string();
        self.validate_source_issues(&source, path_label.unwrap_or(&path), project_root, enabled_packages)
    }

    pub(crate) fn validate_source_issues(
        &self,
        source: &str,
        label: &str,
        project_root: Option<&Path>,
        enabled_packages: Option<&[String]>,
    ) -> Result<Vec<String>, CliError> {
        let node_file = acacia_node::parse_node_file(source).map_err(|source| CliError::NodeParse {
            label: label.to_owned(),
            source,
        })?;

        let issues = self.validate_components(&node_file, project_root, enabled_packages);
        Ok(issues.into_iter().map(|issue| format!("{label}: {issue}")).collect())
    }

    #[cfg(feature = "build")]
    fn validate_components(
        &self,
        node_file: &acacia_node::NodeFile,
        project_root: Option<&Path>,
        enabled_packages: Option<&[String]>,
    ) -> Vec<String> {
        self.inner.validate_node_file(node_file, project_root, enabled_packages)
    }

    #[cfg(not(feature = "build"))]
    fn validate_components(
        &self,
        node_file: &acacia_node::NodeFile,
        project_root: Option<&Path>,
        _enabled_packages: Option<&[String]>,
    ) -> Vec<String> {
        let (canonical, mut issues) = acacia_node::canonicalize_node_components(node_file, &self.registry);
        for node in &canonical.nodes {
            for (component_key, value) in &node.components {
                let payload = match acacia_node::file::try_decode_component_payload(component_key, value) {
                    Ok(payload) => payload,
                    Err(error) => {
                        let error = acacia_node::NodeError::ComponentDeserialize {
                            component: component_key.clone(),
                            message: error.to_string(),
                        };
                        issues.push(format!("node '{}': {error}", node.name));
                        continue;
                    }
                };
                let Some(descriptor) = self.registry.get_by_descriptor_id(payload.descriptor_id) else {
                    let error = acacia_node::NodeError::UnknownComponent(payload.descriptor_id.to_string());
                    issues.push(format!("node '{}': {error}", node.name));
                    continue;
                };
                if let Err(error) =
                    acacia_node::file::decode_component_fields(&descriptor.component_descriptor, &payload.fields)
                {
                    let error = acacia_node::NodeError::ComponentDeserialize {
                        component: descriptor.name.to_string(),
                        message: error.to_string(),
                    };
                    issues.push(format!("node '{}': {error}", node.name));
                }
            }
        }
        if let Some(root) = project_root {
            issues.extend(validate_ignored_references(&self.registry, &canonical, root));
        }
        issues
    }
}

pub(crate) fn find_enclosing_project_root(path: &Path) -> Option<PathBuf> {
    let absolute = std::path::absolute(path).ok()?;
    let start = if absolute.is_dir() {
        absolute.as_path()
    } else {
        absolute.parent()?
    };
    start
        .ancestors()
        .find(|dir| dir.join("acacia.toml").is_file())
        .map(Path::to_path_buf)
}

#[cfg(not(feature = "build"))]
fn validate_ignored_references(
    registry: &acacia_node::NodeComponentRegistry,
    canonical: &acacia_node::NodeFile,
    project_root: &Path,
) -> Vec<String> {
    let ignore = match acacia_project::ignore::ProjectIgnore::load(project_root) {
        Ok(ignore) => ignore,
        Err(error) => return vec![error.to_string()],
    };
    let mut issues = Vec::new();
    for node in &canonical.nodes {
        if let Some(instance) = node.instance.as_deref() {
            let base = instance.split('#').next().unwrap_or(instance);
            if ignore.is_ignored(&project_root.join(base), false) {
                issues.push(format!(
                    "node '{}': instance '{instance}' is ignored by .acaciaignore",
                    node.name
                ));
            }
        }
    }
    if let Ok(store) = acacia_asset::ProjectImportStore::open(project_root)
        && let Ok(references) = acacia_node::collect_resolvable_node_asset_references(registry, canonical)
    {
        for reference in references {
            if let Some(entry) = store.registry().lookup(reference.id) {
                let key = entry.key();
                if key.scheme() == "project" {
                    let path = key.path_without_scheme();
                    let source_path = path.split('#').next().unwrap_or(path);
                    if ignore.is_ignored(&project_root.join(source_path), false) {
                        issues.push(format!(
                            "asset {} ('{source_path}') referenced by '{}' is ignored by .acaciaignore",
                            reference.id,
                            reference.location()
                        ));
                    }
                }
            }
        }
    }
    issues
}

pub(crate) fn project_enabled_packages(project_root: &Path) -> Option<Vec<String>> {
    let manifest = ProjectManifest::load(project_root).ok()?;
    let resolved = manifest.resolve_engine_packages().ok()?;
    Some(resolved.enabled().to_vec())
}

pub fn cmd_validate_node(path: &Path, path_label: Option<&str>) -> Result<(), CliError> {
    let validator = NodeValidator::new();
    let issues = if path == Path::new("-") {
        let source = std::io::read_to_string(std::io::stdin())?;
        validator.validate_source_issues(&source, path_label.unwrap_or("-"), None, None)?
    } else {
        let project_root = find_enclosing_project_root(path);
        let enabled_packages = project_root.as_deref().and_then(project_enabled_packages);
        validator.validate_file_issues(path, path_label, project_root.as_deref(), enabled_packages.as_deref())?
    };
    if issues.is_empty() {
        Ok(())
    } else {
        Err(CliError::ValidationIssues { issues })
    }
}

#[cfg(test)]
#[path = "tests/validate_node/mod.rs"]
mod tests;
