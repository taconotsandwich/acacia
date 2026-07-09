use std::{
    collections::HashSet,
    env,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use super::ProjectError;

const TEMPLATE_METADATA_FILE: &str = "acacia-template.toml";
const SAMPLES_DIR_ENV: &str = "ACACIA_SAMPLES_DIR";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplatePreset {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone)]
pub(super) struct SampleTemplate {
    pub id: String,
    pub aliases: Vec<String>,
    pub label: String,
    pub source_dir: PathBuf,
    pub source_project_name: String,
    pub source_namespace: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplateMetadata {
    id: Option<String>,
    label: Option<String>,
    aliases: Option<Vec<String>>,
    order: Option<u32>,
    scaffold: Option<bool>,
    source_project_name: Option<String>,
    source_namespace: Option<String>,
}

struct CatalogEntry {
    order: u32,
    template: SampleTemplate,
}

struct TemplateCatalog {
    templates: Vec<SampleTemplate>,
}

pub fn bundled_template_presets() -> Result<Vec<TemplatePreset>, ProjectError> {
    Ok(load_catalog()?
        .templates
        .into_iter()
        .map(|template| TemplatePreset {
            id: template.id,
            label: template.label,
        })
        .collect())
}

pub fn default_template_id() -> Result<String, ProjectError> {
    load_catalog()?
        .templates
        .into_iter()
        .next()
        .map(|template| template.id)
        .ok_or_else(|| ProjectError::Other("no sample project templates found".to_string()))
}

pub(super) fn resolve_template(id: &str) -> Result<SampleTemplate, ProjectError> {
    let catalog = load_catalog()?;
    let requested = id.trim();
    for template in &catalog.templates {
        if template.id.eq_ignore_ascii_case(requested)
            || template
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(requested))
        {
            return Ok(template.clone());
        }
    }

    Err(ProjectError::Other(format!(
        "unknown template '{requested}'. Valid templates: {}",
        valid_template_names(&catalog).join(", ")
    )))
}

fn load_catalog() -> Result<TemplateCatalog, ProjectError> {
    if let Some(root) = env::var_os(SAMPLES_DIR_ENV) {
        return load_catalog_from_root(PathBuf::from(root));
    }

    let mut saw_existing_root = false;
    for root in sample_root_candidates() {
        if !root.is_dir() {
            continue;
        }
        saw_existing_root = true;
        let catalog = load_catalog_from_root(root)?;
        if !catalog.templates.is_empty() {
            return Ok(catalog);
        }
    }

    let hint = if saw_existing_root {
        "no sample project templates found"
    } else {
        "samples directory not found"
    };
    Err(ProjectError::Other(format!(
        "{hint}; set {SAMPLES_DIR_ENV} to a samples directory"
    )))
}

fn load_catalog_from_root(root: PathBuf) -> Result<TemplateCatalog, ProjectError> {
    let mut entries = Vec::new();
    let mut seen_names = HashSet::new();
    for entry in std::fs::read_dir(&root)? {
        let entry = entry?;
        let source_dir = entry.path();
        if !source_dir.is_dir() {
            continue;
        }
        let Some(file_name) = source_dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let manifest_path = source_dir.join("acacia.toml");
        let metadata_path = source_dir.join(TEMPLATE_METADATA_FILE);
        if !manifest_path.is_file() {
            if metadata_path.exists() {
                return Err(ProjectError::Other(format!(
                    "sample template '{}' has {TEMPLATE_METADATA_FILE} but no acacia.toml",
                    source_dir.display()
                )));
            }
            continue;
        }

        let metadata = if metadata_path.exists() {
            let text = std::fs::read_to_string(&metadata_path)?;
            toml::from_str::<TemplateMetadata>(&text).map_err(|err| {
                ProjectError::Other(format!("parse {}: {err}", metadata_path.display()))
            })?
        } else {
            TemplateMetadata::default()
        };
        if metadata.scaffold == Some(false) {
            continue;
        }

        let id = metadata.id.unwrap_or_else(|| file_name.to_string());
        validate_template_name("id", &id, &source_dir)?;
        let label = metadata.label.unwrap_or_else(|| label_from_id(&id));
        if label.trim().is_empty() {
            return Err(ProjectError::Other(format!(
                "sample template '{}' has an empty label",
                source_dir.display()
            )));
        }

        let mut aliases = metadata.aliases.unwrap_or_default();
        aliases.retain(|alias| !alias.trim().is_empty());
        for alias in &aliases {
            validate_template_name("alias", alias, &source_dir)?;
        }

        let source_project_name = match metadata.source_project_name {
            Some(name) => name,
            None => manifest_project_name(&manifest_path)?.unwrap_or_else(|| file_name.to_string()),
        };
        if source_project_name.trim().is_empty() {
            return Err(ProjectError::Other(format!(
                "sample template '{}' has an empty source_project_name",
                source_dir.display()
            )));
        }

        for name in std::iter::once(id.as_str()).chain(aliases.iter().map(String::as_str)) {
            let key = name.to_ascii_lowercase();
            if !seen_names.insert(key) {
                return Err(ProjectError::Other(format!(
                    "sample template name '{name}' is declared more than once under {}",
                    root.display()
                )));
            }
        }

        entries.push(CatalogEntry {
            order: metadata.order.unwrap_or(u32::MAX),
            template: SampleTemplate {
                id,
                aliases,
                label,
                source_dir,
                source_project_name,
                source_namespace: metadata.source_namespace,
            },
        });
    }

    entries.sort_by(|left, right| {
        left.order
            .cmp(&right.order)
            .then_with(|| left.template.id.cmp(&right.template.id))
    });
    Ok(TemplateCatalog {
        templates: entries.into_iter().map(|entry| entry.template).collect(),
    })
}

fn sample_root_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            push_candidate(&mut candidates, exe_dir.join("resources/samples"));
            push_candidate(&mut candidates, exe_dir.join("../resources/samples"));
            push_candidate(&mut candidates, exe_dir.join("../Resources/samples"));
            push_candidate(&mut candidates, exe_dir.join("../../Resources/samples"));
            push_candidate(&mut candidates, exe_dir.join("../samples"));
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or(manifest_dir);
    push_candidate(&mut candidates, workspace_root.join("samples"));
    candidates
}

fn push_candidate(candidates: &mut Vec<PathBuf>, path: PathBuf) {
    if !candidates.iter().any(|candidate| candidate == &path) {
        candidates.push(path);
    }
}

fn validate_template_name(kind: &str, name: &str, source_dir: &Path) -> Result<(), ProjectError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed == "."
        || trimmed == ".."
    {
        return Err(ProjectError::Other(format!(
            "sample template '{}' has invalid {kind} '{name}'",
            source_dir.display()
        )));
    }
    Ok(())
}

fn manifest_project_name(manifest_path: &Path) -> Result<Option<String>, ProjectError> {
    let text = std::fs::read_to_string(manifest_path)?;
    let value: toml::Value = toml::from_str(&text)
        .map_err(|err| ProjectError::Other(format!("parse {}: {err}", manifest_path.display())))?;
    Ok(value
        .get("project")
        .and_then(|project| project.get("name"))
        .and_then(toml::Value::as_str)
        .map(str::to_string))
}

fn label_from_id(id: &str) -> String {
    id.split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn valid_template_names(catalog: &TemplateCatalog) -> Vec<String> {
    catalog
        .templates
        .iter()
        .flat_map(|template| {
            std::iter::once(template.id.clone()).chain(template.aliases.iter().cloned())
        })
        .collect()
}
