use super::launch::apply_editor_manifest_support;
use super::lifecycle::now_unix;
use super::*;

pub fn default_project_root() -> PathBuf {
    dirs::home_dir()
        .map(|home| home.join("Documents").join("Acacia"))
        .unwrap_or_else(|| PathBuf::from("Documents/Acacia"))
}

pub fn expand_user_path(path: &Path) -> Result<PathBuf, LauncherError> {
    let text = path.to_string_lossy();
    if text == "~" {
        return dirs::home_dir().ok_or(LauncherError::MissingUserHome);
    }
    if let Some(rest) = text.strip_prefix("~/") {
        return dirs::home_dir()
            .map(|home| home.join(rest))
            .ok_or(LauncherError::MissingUserHome);
    }
    Ok(path.to_path_buf())
}

pub fn set_project_root(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
) -> Result<(), LauncherError> {
    let root = expand_user_path(path.as_ref())?;
    if root.as_os_str().is_empty() {
        return Err(LauncherError::EmptyProjectRoot);
    }
    fs::create_dir_all(&root)?;
    config.project_root = root;
    store.save_config(config)
}

pub fn scan_projects(config: &LauncherConfig) -> Vec<ProjectInfo> {
    scan_projects_with_editor_manifest(config, None)
}

pub fn scan_projects_with_editor_manifest(
    config: &LauncherConfig,
    editor_manifest: Option<&EditorPackageBuildManifest>,
) -> Vec<ProjectInfo> {
    let mut paths = BTreeMap::<PathBuf, Option<u64>>::new();
    if let Ok(entries) = fs::read_dir(&config.project_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && path.join("acacia.toml").exists() {
                paths.entry(path).or_insert(None);
            }
        }
    }
    for record in &config.known_projects {
        paths
            .entry(record.path.clone())
            .or_insert(record.last_opened_unix);
    }
    for record in &config.recent_projects {
        paths
            .entry(record.path.clone())
            .and_modify(|last| {
                if last.is_none() {
                    *last = record.last_opened_unix;
                }
            })
            .or_insert(record.last_opened_unix);
    }

    paths
        .into_iter()
        .map(|(path, last_opened_unix)| {
            apply_editor_manifest_support(
                project_info(config, path, last_opened_unix),
                editor_manifest,
            )
        })
        .collect()
}

pub(crate) fn project_info(
    config: &LauncherConfig,
    path: PathBuf,
    last_opened_unix: Option<u64>,
) -> ProjectInfo {
    let external = !path.starts_with(&config.project_root);
    if !path.exists() {
        return ProjectInfo {
            name: path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Missing Project")
                .to_string(),
            path,
            valid: false,
            external,
            missing: true,
            status: "Missing folder".to_string(),
            requested_engine_packages: Vec::new(),
            engine_packages: Vec::new(),
            platform_targets: Vec::new(),
            last_opened_unix,
        };
    }

    match ProjectManifest::load(&path) {
        Ok(manifest) => {
            let resolved = match manifest.resolve_engine_packages() {
                Ok(resolved) => resolved,
                Err(err) => {
                    return ProjectInfo {
                        name: manifest.project.name,
                        path,
                        valid: false,
                        external,
                        missing: false,
                        status: err.to_string(),
                        requested_engine_packages: manifest.engine.packages.enabled.clone(),
                        engine_packages: Vec::new(),
                        platform_targets: Vec::new(),
                        last_opened_unix,
                    };
                }
            };
            let platform_targets = enabled_platform_build_targets(&resolved)
                .into_iter()
                .map(|target| target.label.to_string())
                .collect();
            ProjectInfo {
                name: manifest.project.name,
                path,
                valid: true,
                external,
                missing: false,
                status: "Ready".to_string(),
                requested_engine_packages: manifest.engine.packages.enabled.clone(),
                engine_packages: resolved.enabled().to_vec(),
                platform_targets,
                last_opened_unix,
            }
        }
        Err(err) => ProjectInfo {
            name: path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Invalid Project")
                .to_string(),
            path,
            valid: false,
            external,
            missing: false,
            status: err.to_string(),
            requested_engine_packages: Vec::new(),
            engine_packages: Vec::new(),
            platform_targets: Vec::new(),
            last_opened_unix,
        },
    }
}

pub fn create_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    name: &str,
    engine_packages: &[String],
) -> Result<ProjectInfo, LauncherError> {
    create_project_with_git(store, config, name, engine_packages, false)
}

pub fn create_project_with_git(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    name: &str,
    engine_packages: &[String],
    skip_git_init: bool,
) -> Result<ProjectInfo, LauncherError> {
    let slug = slug_from_project_name(name)?;
    fs::create_dir_all(&config.project_root)?;
    let project_dir = config.project_root.join(&slug);
    if project_dir.exists() {
        return Err(LauncherError::ProjectAlreadyExists(
            project_dir.display().to_string(),
        ));
    }

    acacia_project::scaffold::create_project_with_packages(
        &project_dir,
        &slug,
        PackageScaffoldOptions {
            force: false,
            engine_packages: engine_packages.to_vec(),
            skip_git_init,
            engine_paths: None,
        },
    )
    .map_err(|err| LauncherError::ProjectCreate(err.to_string()))?;

    add_known_project(config, project_dir.clone());
    mark_recent(config, project_dir.clone());
    store.save_config(config)?;
    Ok(project_info(config, project_dir, Some(now_unix())))
}

pub fn create_project_from_template(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    name: &str,
    template_id: &str,
) -> Result<ProjectInfo, LauncherError> {
    let slug = slug_from_project_name(name)?;
    fs::create_dir_all(&config.project_root)?;
    let project_dir = config.project_root.join(&slug);
    if project_dir.exists() {
        return Err(LauncherError::ProjectAlreadyExists(
            project_dir.display().to_string(),
        ));
    }

    acacia_project::scaffold::create_project(
        &project_dir,
        &slug,
        ScaffoldOptions {
            template_id: template_id.to_string(),
            engine_paths: None,
            ..Default::default()
        },
    )
    .map_err(|err| LauncherError::ProjectCreate(err.to_string()))?;

    add_known_project(config, project_dir.clone());
    mark_recent(config, project_dir.clone());
    store.save_config(config)?;
    Ok(project_info(config, project_dir, Some(now_unix())))
}

pub fn slug_from_project_name(name: &str) -> Result<String, LauncherError> {
    let mut slug = String::new();
    let mut previous_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            previous_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace())
            && !previous_dash
            && !slug.is_empty()
        {
            slug.push('-');
            previous_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        return Err(LauncherError::InvalidProjectName);
    }
    Ok(slug)
}

pub fn register_project(
    store: &LauncherStore,
    config: &mut LauncherConfig,
    path: impl AsRef<Path>,
) -> Result<ProjectInfo, LauncherError> {
    let path = expand_user_path(path.as_ref())?;
    if !path.exists() {
        return Err(LauncherError::ProjectNotFound(path.display().to_string()));
    }
    ProjectManifest::load(&path)?;
    add_known_project(config, path.clone());
    store.save_config(config)?;
    Ok(project_info(config, path, None))
}

pub fn package_options_for_selection(
    selected_engine_packages: &[String],
) -> Result<Vec<ProjectPackageInfo>, LauncherError> {
    package_options_for_selection_with_editor_manifest(selected_engine_packages, None)
}

pub fn package_options_for_selection_with_editor_manifest(
    selected_engine_packages: &[String],
    editor_manifest: Option<&EditorPackageBuildManifest>,
) -> Result<Vec<ProjectPackageInfo>, LauncherError> {
    let resolved = resolve_engine_packages(selected_engine_packages.iter().map(String::as_str))?;
    let selected = selected_engine_packages
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    Ok(catalog()
        .iter()
        .filter(|spec| spec.domain != EnginePackageDomain::Editor)
        .map(|spec| ProjectPackageInfo {
            supported: editor_manifest
                .map(|manifest| manifest.enabled.iter().any(|package| package == spec.id))
                .unwrap_or(true),
            id: spec.id.to_string(),
            display_name: spec.display_name.to_string(),
            description: spec.description.to_string(),
            domain: package_domain_label(spec.domain).to_string(),
            requested: selected.contains(spec.id),
            enabled: resolved.contains(spec.id),
            editable: spec.kind == EnginePackageKind::Optional
                && editor_manifest
                    .map(|manifest| manifest.enabled.iter().any(|package| package == spec.id))
                    .unwrap_or(true),
        })
        .collect())
}

/// Launcher-facing named templates from the canonical sample catalog.
pub fn template_presets() -> Result<Vec<(String, String)>, LauncherError> {
    Ok(acacia_project::scaffold::bundled_template_presets()
        .map_err(|err| LauncherError::ProjectCreate(err.to_string()))?
        .into_iter()
        .map(|preset| (preset.id, preset.label))
        .collect())
}

/// The explicit default in the canonical sample catalog.
pub fn default_template_id() -> Result<String, LauncherError> {
    acacia_project::scaffold::default_template_id()
        .map_err(|err| LauncherError::ProjectCreate(err.to_string()))
}

/// Resolve a named template to the package list in its canonical sample.
pub fn packages_for_template(id: &str) -> Result<Vec<String>, LauncherError> {
    acacia_project::scaffold::template_project_packages(id)
        .map_err(|err| LauncherError::ProjectCreate(err.to_string()))
}

fn package_domain_label(domain: EnginePackageDomain) -> &'static str {
    match domain {
        EnginePackageDomain::Core => "Core",
        EnginePackageDomain::Editor => "Editor",
        EnginePackageDomain::Feature => "Feature",
        EnginePackageDomain::Tooling => "Tooling",
        EnginePackageDomain::BuildFoundation => "Build",
        EnginePackageDomain::Platform => "Platform",
    }
}

fn add_known_project(config: &mut LauncherConfig, path: PathBuf) {
    if !config
        .known_projects
        .iter()
        .any(|record| record.path == path)
    {
        config.known_projects.push(ProjectRecord {
            path,
            last_opened_unix: None,
        });
    }
}

pub(super) fn mark_recent(config: &mut LauncherConfig, path: PathBuf) {
    let now = now_unix();
    upsert_record(&mut config.known_projects, path.clone(), Some(now));
    config.recent_projects.retain(|record| record.path != path);
    config.recent_projects.insert(
        0,
        ProjectRecord {
            path,
            last_opened_unix: Some(now),
        },
    );
    config.recent_projects.truncate(20);
}

fn upsert_record(records: &mut Vec<ProjectRecord>, path: PathBuf, last_opened_unix: Option<u64>) {
    if let Some(record) = records.iter_mut().find(|record| record.path == path) {
        record.last_opened_unix = last_opened_unix.or(record.last_opened_unix);
    } else {
        records.push(ProjectRecord {
            path,
            last_opened_unix,
        });
    }
}
