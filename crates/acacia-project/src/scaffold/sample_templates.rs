use std::{
    collections::{HashMap, HashSet},
    env,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use super::ProjectError;

const CATALOG_FILE: &str = "catalog.toml";
const CATALOG_SCHEMA_V1: u32 = 1;
const SAMPLES_DIR_ENV: &str = "ACACIA_SAMPLES_DIR";
const CANONICAL_SAMPLE_IDS: [&str; 4] = ["core", "2d-minimal", "3d-minimal", "rust-minimal"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplatePreset {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone)]
pub(super) struct SampleTemplate {
    pub id: String,
    pub label: String,
    pub source_dir: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogFile {
    schema: u32,
    default: String,
    samples: Vec<CatalogSample>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogSample {
    id: String,
    label: String,
    order: u32,
}

struct TemplateCatalog {
    default: String,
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
    Ok(load_catalog()?.default)
}

pub fn template_project_packages(id: &str) -> Result<Vec<String>, ProjectError> {
    let template = resolve_template(id)?;
    let manifest = crate::manifest::ProjectManifest::load(&template.source_dir)
        .map_err(|err| ProjectError::Other(err.to_string()))?;
    Ok(manifest.engine.packages.enabled)
}

pub fn sample_project_path(id: &str) -> Result<PathBuf, ProjectError> {
    Ok(resolve_template(id)?.source_dir)
}

pub(super) fn resolve_template(id: &str) -> Result<SampleTemplate, ProjectError> {
    let catalog = load_catalog()?;
    catalog
        .templates
        .into_iter()
        .find(|template| template.id == id)
        .ok_or_else(|| {
            ProjectError::Other(format!(
                "unknown template '{id}'. Valid templates: {}",
                CANONICAL_SAMPLE_IDS.join(", ")
            ))
        })
}

fn load_catalog() -> Result<TemplateCatalog, ProjectError> {
    if let Some(root) = env::var_os(SAMPLES_DIR_ENV) {
        return load_catalog_from_root(PathBuf::from(root));
    }

    for root in sample_root_candidates() {
        if root.is_dir() {
            return load_catalog_from_root(root);
        }
    }

    Err(ProjectError::Other(format!(
        "samples directory not found; set {SAMPLES_DIR_ENV} to the directory containing {CATALOG_FILE}"
    )))
}

fn load_catalog_from_root(root: PathBuf) -> Result<TemplateCatalog, ProjectError> {
    let catalog_path = root.join(CATALOG_FILE);
    let text = std::fs::read_to_string(&catalog_path)
        .map_err(|err| ProjectError::Other(format!("read {}: {err}", catalog_path.display())))?;
    let file = toml::from_str::<CatalogFile>(&text)
        .map_err(|err| ProjectError::Other(format!("parse {}: {err}", catalog_path.display())))?;
    validate_catalog(root, file)
}

fn validate_catalog(root: PathBuf, file: CatalogFile) -> Result<TemplateCatalog, ProjectError> {
    if file.schema != CATALOG_SCHEMA_V1 {
        return Err(ProjectError::Other(format!(
            "sample catalog schema {} is unsupported; expected v1",
            file.schema
        )));
    }

    let canonical_ids = CANONICAL_SAMPLE_IDS.iter().copied().collect::<HashSet<_>>();
    let declared_ids = file
        .samples
        .iter()
        .map(|sample| sample.id.as_str())
        .collect::<HashSet<_>>();
    if file.samples.len() != CANONICAL_SAMPLE_IDS.len() || declared_ids != canonical_ids {
        return Err(ProjectError::Other(format!(
            "sample catalog must declare exactly: {}",
            CANONICAL_SAMPLE_IDS.join(", ")
        )));
    }
    if !canonical_ids.contains(file.default.as_str()) {
        return Err(ProjectError::Other(format!(
            "sample catalog default '{}' is not canonical",
            file.default
        )));
    }

    let mut orders = HashMap::new();
    let mut templates = Vec::with_capacity(file.samples.len());
    for sample in file.samples {
        if sample.label.trim().is_empty() {
            return Err(ProjectError::Other(format!(
                "sample '{}' has an empty label",
                sample.id
            )));
        }
        if let Some(previous) = orders.insert(sample.order, sample.id.clone()) {
            return Err(ProjectError::Other(format!(
                "samples '{previous}' and '{}' both use order {}",
                sample.id, sample.order
            )));
        }

        let source_dir = root.join(&sample.id);
        validate_sample_project(&source_dir, &sample.id)?;
        templates.push((
            sample.order,
            SampleTemplate {
                id: sample.id,
                label: sample.label,
                source_dir,
            },
        ));
    }
    validate_sample_directories(&root, &canonical_ids)?;

    templates.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.id.cmp(&right.1.id))
    });
    Ok(TemplateCatalog {
        default: file.default,
        templates: templates
            .into_iter()
            .map(|(_, template)| template)
            .collect(),
    })
}

fn validate_sample_project(source_dir: &Path, id: &str) -> Result<(), ProjectError> {
    if source_dir.file_name().and_then(|name| name.to_str()) != Some(id) {
        return Err(ProjectError::Other(format!(
            "sample id '{id}' does not match directory {}",
            source_dir.display()
        )));
    }
    let manifest_path = source_dir.join("acacia.toml");
    if !manifest_path.is_file() {
        return Err(ProjectError::Other(format!(
            "sample '{id}' is missing {}",
            manifest_path.display()
        )));
    }
    let store = acacia_asset::ProjectImportStore::open_immutable(source_dir)
        .map_err(|error| ProjectError::Other(format!("sample '{id}' import store: {error}")))?;
    if store.generation_sha256().is_none() {
        return Err(ProjectError::Other(format!(
            "sample '{id}' has no active project import generation"
        )));
    }

    let manifest = crate::manifest::ProjectManifest::load(source_dir)
        .map_err(|err| ProjectError::Other(format!("sample '{id}': {err}")))?;
    if manifest.project.name != id {
        return Err(ProjectError::Other(format!(
            "sample '{id}' project name must also be '{id}', found '{}'",
            manifest.project.name
        )));
    }
    let startup_world = manifest.build.startup_world.ok_or_else(|| {
        ProjectError::Other(format!("sample '{id}' must declare build.startup_world"))
    })?;
    let startup_path = source_dir.join(&startup_world);
    if !startup_path.is_file() {
        return Err(ProjectError::Other(format!(
            "sample '{id}' startup world does not exist: {}",
            startup_path.display()
        )));
    }
    Ok(())
}

fn validate_sample_directories(
    root: &Path,
    canonical_ids: &HashSet<&str>,
) -> Result<(), ProjectError> {
    let mut directories = HashSet::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| ProjectError::Other("sample directory name is not UTF-8".to_string()))?;
        directories.insert(name);
    }
    let expected = canonical_ids
        .iter()
        .map(|id| (*id).to_string())
        .collect::<HashSet<_>>();
    if directories != expected {
        return Err(ProjectError::Other(format!(
            "samples directory must contain exactly: {}",
            CANONICAL_SAMPLE_IDS.join(", ")
        )));
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_catalog_is_exact_and_ordered() {
        let catalog = load_catalog().unwrap();
        let ids = catalog
            .templates
            .iter()
            .map(|template| template.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(catalog.default, "3d-minimal");
        assert_eq!(ids, ["3d-minimal", "2d-minimal", "core", "rust-minimal"]);
    }

    /// A sample's `.acacia/imports/objects` directory is gitignored, so an
    /// output blob a manifest names can never be committed beside it. A
    /// committed manifest that still records outputs resolves to a blob no
    /// checkout has, and the first import of the sample -- or of any project
    /// scaffolded from it, which copies the cache verbatim -- fails looking
    /// that blob up.
    #[test]
    fn committed_sample_generations_record_no_outputs() {
        let catalog = load_catalog().unwrap();
        for template in &catalog.templates {
            let generations = template.source_dir.join(".acacia/imports/generations");
            for generation in std::fs::read_dir(&generations).unwrap() {
                let manifests = generation.unwrap().path().join("manifests");
                for manifest in std::fs::read_dir(&manifests).unwrap() {
                    let path = manifest.unwrap().path();
                    let text = std::fs::read_to_string(&path).unwrap();
                    assert!(
                        !text.contains("object_sha256"),
                        "sample '{}' commits an import manifest naming an output blob, \
                         but objects/ is gitignored and never committed: {}",
                        template.id,
                        path.display()
                    );
                }
            }
        }
    }

    #[test]
    fn legacy_template_names_are_rejected() {
        for id in ["default", "2d", "3d", "scaffold-project", "2D-MINIMAL"] {
            assert!(resolve_template(id).is_err(), "{id} must not resolve");
        }
    }
}
