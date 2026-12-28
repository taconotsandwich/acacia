use std::path::{Path, PathBuf};

use acacia_asset::{AssetRegistry, ProjectImportStore};
use acacia_project::ignore::ProjectIgnore;

use crate::error::CliError;
use crate::manifest::ProjectManifest;

#[derive(Clone, Copy, Default)]
pub(crate) struct NodeCheckContext<'a> {
    pub(crate) project_root: Option<&'a Path>,
    pub(crate) enabled_packages: Option<&'a [String]>,
    pub(crate) ignore: Option<&'a ProjectIgnore>,
    pub(crate) asset_registry: Option<&'a AssetRegistry>,
}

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
        context: NodeCheckContext<'_>,
    ) -> Result<Vec<String>, CliError> {
        let source = std::fs::read_to_string(path)?;
        let path = path.display().to_string();
        self.validate_source_issues(&source, path_label.unwrap_or(&path), context)
    }

    pub(crate) fn validate_source_issues(
        &self,
        source: &str,
        label: &str,
        context: NodeCheckContext<'_>,
    ) -> Result<Vec<String>, CliError> {
        let node_file = acacia_node::parse_node_file(source).map_err(|source| CliError::NodeParse {
            label: label.to_owned(),
            source,
        })?;

        let issues = self.validate_components(&node_file, context);
        Ok(issues.into_iter().map(|issue| format!("{label}: {issue}")).collect())
    }

    #[cfg(feature = "build")]
    fn validate_components(&self, node_file: &acacia_node::NodeFile, context: NodeCheckContext<'_>) -> Vec<String> {
        self.inner.validate_node_file_with_ignore(
            node_file,
            context.project_root,
            context.enabled_packages,
            context.ignore,
            context.asset_registry,
        )
    }

    #[cfg(not(feature = "build"))]
    fn validate_components(&self, node_file: &acacia_node::NodeFile, context: NodeCheckContext<'_>) -> Vec<String> {
        let _ = (context.project_root, context.enabled_packages);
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
        if let Some(ignore) = context.ignore {
            let instances = canonical
                .nodes
                .iter()
                .filter_map(|node| node.instance.as_deref().map(|instance| (&*node.name, instance)));
            let asset_refs = acacia_node::collect_resolvable_node_asset_references(&self.registry, &canonical)
                .unwrap_or_default()
                .into_iter()
                .map(|reference| (reference.id, reference.location()));
            issues.extend(ignore.validate_node_references(instances, asset_refs, context.asset_registry));
        }
        issues
    }
}

pub(crate) fn has_project_manifest_or_legacy(dir: &Path) -> bool {
    matches!(
        acacia_project::manifest::find_project_manifest(dir),
        Ok(_)
            | Err(
                acacia_project::manifest::ManifestError::MultipleManifests { .. }
                    | acacia_project::manifest::ManifestError::LegacyManifestFound { .. }
            )
    )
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
        .find(|dir| has_project_manifest_or_legacy(dir))
        .map(Path::to_path_buf)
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
        validator.validate_source_issues(&source, path_label.unwrap_or("-"), NodeCheckContext::default())?
    } else {
        let project_root = find_enclosing_project_root(path);
        let enabled_packages = project_root.as_deref().and_then(project_enabled_packages);
        let ignore = project_root
            .as_deref()
            .map(ProjectIgnore::load)
            .transpose()
            .map_err(|error| CliError::ValidationIssues {
                issues: vec![error.to_string()],
            })?;
        let store = project_root
            .as_deref()
            .and_then(|root| ProjectImportStore::open(root).ok());
        validator.validate_file_issues(
            path,
            path_label,
            NodeCheckContext {
                project_root: project_root.as_deref(),
                enabled_packages: enabled_packages.as_deref(),
                ignore: ignore.as_ref(),
                asset_registry: store.as_ref().map(ProjectImportStore::registry),
            },
        )?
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
