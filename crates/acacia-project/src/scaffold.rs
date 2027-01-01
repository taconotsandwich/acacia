use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use acacia_engine_packages::{ResolvedEnginePackages, resolve_engine_packages};
use acacia_paths::nuget_config::{GENERATED_NUGET_CONFIG_FILE_NAME, is_generated_nuget_config};

mod dotnet_project;
mod rust_project;
mod sample_templates;
mod templates;

pub use dotnet_project::{
    EntryProjectError, PROJECT_AUDIO_MIXER_CONFIG, PROJECT_INPUT_SETTINGS, collect_csprojs, csproj_assembly_name,
    ensure_csproj, ensure_sln, resolve_entry_csproj, write_dotnet_global_json,
};
pub use sample_templates::{
    TemplatePreset, bundled_template_preset_pairs, bundled_template_presets, default_template_id, sample_project_path,
    template_project_packages,
};
use templates::*;
pub use templates::{ACACIA_SDK_VERSION, pinned_project_global_json};

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error(transparent)]
    InvalidProjectName(#[from] crate::manifest::InvalidProjectName),

    #[error(transparent)]
    IO(#[from] std::io::Error),

    #[error("{0}")]
    EnginePackages(#[from] acacia_engine_packages::EnginePackageError),

    #[error("{0}")]
    CargoWorkspace(#[source] Box<crate::cargo_workspace::ProjectWorkspaceError>),

    #[error("{0}")]
    Manifest(#[source] Box<crate::manifest::ManifestError>),

    #[error("parse {}: {source}", path.display())]
    EditToml {
        path: PathBuf,
        #[source]
        source: Box<toml_edit::TomlError>,
    },

    #[error("read {}: {source}", path.display())]
    ReadCatalog {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("parse {}: {source}", path.display())]
    ParseCatalog {
        path: PathBuf,
        #[source]
        source: Box<toml::de::Error>,
    },

    #[error("sample '{id}' import store: {source}")]
    SampleImportStore {
        id: String,
        #[source]
        source: Box<acacia_asset::AssetRegistryError>,
    },

    #[error("sample '{id}': {source}")]
    SampleManifest {
        id: String,
        #[source]
        source: Box<crate::manifest::ManifestError>,
    },

    #[error("directory '{}' already exists. Use --force to overwrite.", path.display())]
    DirectoryExists { path: PathBuf },

    #[error(
        "git failed to {action} project: {}",
        if stderr.is_empty() {
            "git exited without an error message"
        } else {
            stderr.as_str()
        }
    )]
    GitNonZeroExit {
        action: &'static str,
        status: std::process::ExitStatus,
        stderr: String,
    },

    #[error("unknown template '{id}'. Valid templates: {}", sample_templates::CANONICAL_SAMPLE_IDS.join(", "))]
    UnknownTemplate { id: String },

    #[error(
        "samples directory not found; set {} to the directory containing {}",
        sample_templates::SAMPLES_DIR_ENV,
        sample_templates::CATALOG_FILE
    )]
    SamplesDirectoryNotFound,

    #[error("sample catalog schema {actual} is unsupported; expected {expected}")]
    UnsupportedCatalogSchema { actual: u32, expected: u32 },

    #[error("sample catalog must declare exactly: {}", sample_templates::CANONICAL_SAMPLE_IDS.join(", "))]
    CatalogSampleSetMismatch,

    #[error("sample catalog default '{default}' is not canonical")]
    NonCanonicalCatalogDefault { default: String },

    #[error("sample '{id}' has an empty {field}")]
    EmptySampleField { id: String, field: &'static str },

    #[error("samples '{first}' and '{second}' both use order {order}")]
    DuplicateSampleOrder { first: String, second: String, order: u32 },

    #[error("sample id '{id}' does not match directory {}", path.display())]
    SampleIdDirectoryMismatch { id: String, path: PathBuf },

    #[error("sample '{id}' is missing {}", path.display())]
    SampleMissingManifest { id: String, path: PathBuf },

    #[error("sample '{id}' has no active project import generation")]
    SampleMissingImportGeneration { id: String },

    #[error("sample '{id}' project name must also be '{id}', found '{actual}'")]
    SampleProjectNameMismatch { id: String, actual: String },

    #[error("sample '{id}' must declare build.startup_world")]
    SampleMissingStartupWorld { id: String },

    #[error("sample '{id}' startup world does not exist: {}", path.display())]
    SampleMissingStartupWorldFile { id: String, path: PathBuf },

    #[error("sample directory name is not UTF-8")]
    NonUtf8SampleDirectoryName { path: PathBuf },

    #[error("samples directory must contain exactly: {}", sample_templates::CANONICAL_SAMPLE_IDS.join(", "))]
    SamplesDirectoryMismatch,

    #[error(
        "{} pins .NET SDK {project}, newer than this engine's {pinned}: \
         the project was pinned by a newer engine",
        path.display()
    )]
    NewerDotnetSdkPin {
        path: PathBuf,
        project: String,
        pinned: String,
    },

    #[error(
        "existing {} does not match Acacia's pinned .NET SDK configuration; expected:\n{}",
        path.display(),
        expected.trim_end()
    )]
    ForeignDotnetSdkPin { path: PathBuf, expected: String },
}

impl From<crate::cargo_workspace::ProjectWorkspaceError> for ProjectError {
    fn from(error: crate::cargo_workspace::ProjectWorkspaceError) -> Self {
        Self::CargoWorkspace(Box::new(error))
    }
}

impl From<crate::manifest::ManifestError> for ProjectError {
    fn from(error: crate::manifest::ManifestError) -> Self {
        Self::Manifest(Box::new(error))
    }
}

/// Paths to engine DLLs resolved at build/editor time.
pub struct EnginePaths {
    pub engine_dll: PathBuf,
    pub source_generator_dll: Option<PathBuf>,
    /// Path to the built `Acacia.Weaver.dll` host tool.
    pub weaver_dll: Option<PathBuf>,
    /// Path to the `Acacia.Editor.dll` built with `engine_dll`: the one
    /// beside it, or for an editor run out of cargo output, the one that
    /// editor loads.
    pub editor_dll: Option<PathBuf>,
}

/// The `Acacia.Editor.dll` shipped in the same directory as `engine_dll`.
///
/// The editor assembly is compiled against one engine build, so it is taken
/// only from beside that build and never searched for elsewhere.
pub fn editor_dll_beside(engine_dll: &Path) -> Option<PathBuf> {
    let editor_dll = engine_dll.with_file_name("Acacia.Editor.dll");
    editor_dll.is_file().then_some(editor_dll)
}

/// Derive a valid C# namespace root from a project name.
///
/// The name is split on every non-alphanumeric boundary and pascal-cased, then
/// the result is guaranteed to be a legal C# identifier: an empty result, or one
/// that would begin with anything other than an ASCII letter, is prefixed
/// with `Project`. A project may legally be named with a leading digit (e.g.
/// `3d-game`), but a C# namespace may not begin with one, so `3d-game`
/// becomes `Project3dGame`.
///
/// This is the single derivation for the scripts-build pipeline: the scaffolded
/// `RootNamespace`, `.csproj`/`.sln` stems and `SampleBehaviour.cs`, and
/// editor-created scripts all route through it, so every `.cs` in a project --
/// including what the generators emit under the `RootNamespace` -- shares one
/// namespace root.
pub fn csharp_project_namespace(name: &str) -> String {
    let mut out = String::new();
    for part in name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
    {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
    }
    match out.chars().next() {
        Some(first) if first.is_ascii_alphabetic() => out,
        _ => format!("Project{out}"),
    }
}

/// Options for creating a project from one exact canonical sample.
pub struct ScaffoldOptions {
    /// Overwrite the target directory if it already exists.
    pub force: bool,

    /// Exact canonical sample-template id.
    pub template_id: String,

    /// Skip the `git init` step that the scaffold runs at the end. Useful for
    /// projects that already live inside another repo or shouldn't have their
    /// own.
    pub skip_git_init: bool,
}

impl Default for ScaffoldOptions {
    fn default() -> Self {
        Self {
            force: false,
            template_id: "sample-3d-minimal".to_string(),
            skip_git_init: false,
        }
    }
}

#[derive(Default)]
pub struct PackageScaffoldOptions {
    pub force: bool,
    pub engine_packages: Vec<String>,
    pub skip_git_init: bool,
}

struct PackageScaffoldPlan {
    options: PackageScaffoldOptions,
    resolved_packages: ResolvedEnginePackages,
    sample_id: &'static str,
}

impl PackageScaffoldPlan {
    fn resolve(options: PackageScaffoldOptions) -> Result<Self, ProjectError> {
        let resolved_packages = resolve_engine_packages(options.engine_packages.iter().map(String::as_str))?;
        let sample_id = sample_id_for_packages(&resolved_packages);
        Ok(Self {
            options,
            resolved_packages,
            sample_id,
        })
    }
}

fn sample_id_for_packages(engine_packages: &ResolvedEnginePackages) -> &'static str {
    // Rust scripting wins over the renderer samples because only this sample
    // ships the plugin crate and the `[native_plugins]` wiring that points at
    // it. The enabled-packages list is rewritten after the copy anyway, so a
    // request that mixes Rust scripting with a renderer still gets exactly the
    // packages it asked for.
    if engine_packages.contains("acacia-script-rs") {
        "sample-rust-minimal"
    } else if engine_packages.contains("acacia-rendering3d") {
        "sample-3d-minimal"
    } else if engine_packages.contains("acacia-rendering2d") {
        "sample-2d-minimal"
    } else {
        "sample-core"
    }
}

pub fn create_project(project_dir: &Path, name: &str, options: ScaffoldOptions) -> Result<(), ProjectError> {
    let ScaffoldOptions {
        force,
        template_id,
        skip_git_init,
    } = options;
    let template = sample_templates::resolve_template(&template_id)?;
    create_project_from_sample(project_dir, name, force, &template, skip_git_init)
}

fn create_project_from_sample(
    project_dir: &Path,
    name: &str,
    force: bool,
    template: &sample_templates::SampleTemplate,
    skip_git_init: bool,
) -> Result<(), ProjectError> {
    crate::manifest::validate_project_name(name)?;
    if project_dir.exists() {
        if !force {
            return Err(ProjectError::DirectoryExists {
                path: project_dir.to_path_buf(),
            });
        }
        std::fs::remove_dir_all(project_dir)?;
    }

    copy_sample_tree(&template.source_dir, project_dir)?;
    finalize_sample_project(project_dir, name, &template.source_dir)?;
    if !skip_git_init {
        init_git(project_dir)?;
    }
    Ok(())
}

fn copy_sample_tree(source_dir: &Path, project_dir: &Path) -> Result<(), ProjectError> {
    std::fs::create_dir_all(project_dir)?;
    copy_sample_dir(source_dir, project_dir)
}

fn copy_sample_dir(source_dir: &Path, dest_dir: &Path) -> Result<(), ProjectError> {
    std::fs::create_dir_all(dest_dir)?;
    let mut entries = std::fs::read_dir(source_dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let file_name = entry.file_name();
        let source = entry.path();
        if should_skip_sample_entry(&file_name) || is_generated_sample_nuget_config(&source, &file_name)? {
            continue;
        }
        let dest = dest_dir.join(&file_name);
        if source.is_dir() {
            copy_sample_dir(&source, &dest)?;
        } else {
            copy_sample_file(&source, &dest)?;
        }
    }
    Ok(())
}

/// Copies a sample file into a new project as a fresh file the user may edit,
/// even when the sample is read-only, as in an engine installed into a
/// read-only prefix. On Unix the copy keeps the sample's executable bits.
fn copy_sample_file(source: &Path, dest: &Path) -> Result<(), ProjectError> {
    std::fs::write(dest, std::fs::read(source)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let executable = std::fs::metadata(source)?.permissions().mode() & 0o111;
        let mut permissions = std::fs::metadata(dest)?.permissions();
        permissions.set_mode(permissions.mode() | executable);
        std::fs::set_permissions(dest, permissions)?;
    }
    Ok(())
}

fn should_skip_sample_entry(file_name: &OsStr) -> bool {
    matches!(
        file_name.to_str(),
        Some(".git" | ".acacia" | "caches" | "target" | acacia_paths::PROJECT_BUILDS_DIR)
    )
}

/// Whether a sample's file is the NuGet configuration a script build generated
/// in it, which names folders of this machine. The sample's own configuration
/// is part of the sample.
fn is_generated_sample_nuget_config(source: &Path, file_name: &OsStr) -> Result<bool, ProjectError> {
    Ok(file_name.eq_ignore_ascii_case(GENERATED_NUGET_CONFIG_FILE_NAME)
        && source.is_file()
        && is_generated_nuget_config(&std::fs::read(source)?))
}

fn finalize_sample_project(project_dir: &Path, name: &str, template_dir: &Path) -> Result<(), ProjectError> {
    std::fs::create_dir_all(acacia_paths::project_cache_dir(project_dir))?;
    rename_sample_manifest(project_dir, name)?;
    crate::cargo_workspace::load(project_dir)?;
    rust_project::rewrite_native_plugin_dependency_paths(project_dir, template_dir)?;
    apply_sample_package_defaults(project_dir)?;

    if project_has_csharp(project_dir)? {
        write_dotnet_global_json(project_dir)?;
    }

    Ok(())
}

/// Apply the packages `<name>.acaprj` currently enables to a new project: the
/// dimension features of its native-plugin crates and its render pipeline
/// settings.
///
/// The package-driven path rewrites the enabled list after the sample copy, so
/// it applies them again with the user's resolved set; this call carries the
/// sample's own list, which is all a template scaffold has.
fn apply_sample_package_defaults(project_dir: &Path) -> Result<(), ProjectError> {
    let manifest = crate::manifest::ProjectManifest::load(project_dir)?;
    let resolved_packages = manifest.resolve_engine_packages()?;
    rust_project::apply_engine_package_features(project_dir, &resolved_packages)?;
    write_render_pipeline_settings(project_dir, &resolved_packages)?;
    write_sort_layers_settings(project_dir, &resolved_packages)
}

/// A new project that draws 3D starts the cameras that set no exposure mode in
/// automatic exposure. The settings name no renderer, so the plugin-assembled
/// pipeline stays its default. A project without them, one made before this,
/// keeps the engine's Fixed default and so its brightness.
fn write_render_pipeline_settings(project_dir: &Path, packages: &ResolvedEnginePackages) -> Result<(), ProjectError> {
    if !packages.contains("acacia-rendering3d") {
        return Ok(());
    }
    let settings_dir = project_dir.join("settings/project");
    std::fs::create_dir_all(&settings_dir)?;
    std::fs::write(settings_dir.join("render_pipeline.acaciadata"), DEFAULT_RENDER_PIPELINE)?;
    Ok(())
}

/// Projects enabling rendering start with the engine-wide sort-layer table
/// (`["Default", "UI"]`) shared across 2D and world UI.
fn write_sort_layers_settings(project_dir: &Path, packages: &ResolvedEnginePackages) -> Result<(), ProjectError> {
    if !packages.contains("acacia-rendering") {
        return Ok(());
    }
    let settings_dir = project_dir.join("settings/project");
    let path = settings_dir.join("sort_layers.acaciadata");
    if path.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(&settings_dir)?;
    std::fs::write(path, DEFAULT_SORT_LAYERS)?;
    Ok(())
}

fn rename_sample_manifest(project_dir: &Path, name: &str) -> Result<(), ProjectError> {
    let current = crate::manifest::find_project_manifest(project_dir)?;
    let target = project_dir.join(crate::manifest::project_manifest_filename(name));
    if current != target {
        std::fs::rename(&current, &target)?;
    }
    crate::manifest::write_manifest_save_name(&target, name)?;
    Ok(())
}

fn rewrite_manifest_packages(
    manifest_path: &Path,
    engine_packages: &[String],
    scaffold_csharp: bool,
) -> Result<(), ProjectError> {
    let text = std::fs::read_to_string(manifest_path)?;
    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|source| ProjectError::EditToml {
            path: manifest_path.to_path_buf(),
            source: Box::new(source),
        })?;
    let mut enabled = toml_edit::Array::new();
    for package in engine_packages {
        enabled.push(package.as_str());
    }
    document["engine"]["packages"]["enabled"] = toml_edit::value(enabled);
    if scaffold_csharp {
        document["scripting"]["runtime"] = toml_edit::value("coreclr");
        document["scripting"]["entry_assembly"] = toml_edit::value("GameAssembly");
    } else {
        document.remove("scripting");
    }
    std::fs::write(manifest_path, document.to_string())?;
    Ok(())
}

fn project_has_csharp(project_dir: &Path) -> Result<bool, ProjectError> {
    let scripts_dir = project_dir.join("assets/scripts/csharp");
    if !scripts_dir.is_dir() {
        return Ok(false);
    }
    for entry in std::fs::read_dir(scripts_dir)? {
        let entry = entry?;
        if entry.path().extension().and_then(OsStr::to_str) == Some("csproj") {
            return Ok(true);
        }
    }
    Ok(false)
}

fn init_git(project_dir: &Path) -> Result<(), ProjectError> {
    init_git_with_program(project_dir, OsStr::new("git"))
}

/// Make the project a repository. A computer without `git` keeps the project,
/// which is whole without one, and is told what it lacks.
///
/// An inherited `GIT_DIR`, `GIT_WORK_TREE` or `GIT_INDEX_FILE` would initialize
/// and configure another repository instead of the project's, so both commands
/// clear them.
fn init_git_with_program(project_dir: &Path, git_program: &OsStr) -> Result<(), ProjectError> {
    let output = std::process::Command::new(git_program)
        .arg("init")
        .arg(project_dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output();
    let output = match output {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            tracing::warn!(
                "git is not installed, so {} has no Git repository. Install git and run `git init` and \
                 `git config --local include.path ../.gitconfig` in it to add one.",
                project_dir.display()
            );
            return Ok(());
        }
        output => output?,
    };
    require_git_success("initialize", output)?;

    let output = std::process::Command::new(git_program)
        .arg("-C")
        .arg(project_dir)
        .args(["config", "--local", "include.path", "../.gitconfig"])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()?;
    require_git_success("configure", output)
}

fn require_git_success(action: &'static str, output: std::process::Output) -> Result<(), ProjectError> {
    if output.status.success() {
        return Ok(());
    }

    Err(ProjectError::GitNonZeroExit {
        action,
        status: output.status,
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}

pub fn create_project_with_packages(
    project_dir: &Path,
    name: &str,
    options: PackageScaffoldOptions,
) -> Result<(), ProjectError> {
    let plan = PackageScaffoldPlan::resolve(options)?;
    create_project_package_driven(project_dir, name, plan)
}

fn create_project_package_driven(
    project_dir: &Path,
    name: &str,
    plan: PackageScaffoldPlan,
) -> Result<(), ProjectError> {
    let PackageScaffoldPlan {
        options,
        resolved_packages,
        sample_id,
    } = plan;
    let PackageScaffoldOptions {
        force,
        engine_packages,
        skip_git_init,
    } = options;
    let template = sample_templates::resolve_template(sample_id)?;
    create_project_from_sample(project_dir, name, force, &template, true)?;

    let has_input_settings = resolved_packages.contains("acacia-input");
    let has_audio_settings = resolved_packages.contains("acacia-audio");
    let has_physics3d_settings = resolved_packages.contains("acacia-physics3d");
    let has_physics2d_settings = resolved_packages.contains("acacia-physics2d");
    let scaffold_csharp = resolved_packages.contains("acacia-script-cs");

    std::fs::create_dir_all(project_dir.join("settings/project"))?;
    std::fs::create_dir_all(project_dir.join("settings/player"))?;
    if scaffold_csharp {
        std::fs::create_dir_all(project_dir.join("assets/scripts/csharp"))?;
    }

    let manifest_path = crate::manifest::find_project_manifest(project_dir)?;
    rewrite_manifest_packages(&manifest_path, &engine_packages, scaffold_csharp)?;
    // After the rewrite, never before it: until now the enabled list is still
    // the sample's, not the set the user asked for.
    rust_project::apply_engine_package_features(project_dir, &resolved_packages)?;
    write_render_pipeline_settings(project_dir, &resolved_packages)?;
    write_sort_layers_settings(project_dir, &resolved_packages)?;

    if has_input_settings {
        std::fs::write(project_dir.join(PROJECT_INPUT_SETTINGS), DEFAULT_INPUT)?;
    }

    if has_audio_settings {
        std::fs::write(project_dir.join(PROJECT_AUDIO_MIXER_CONFIG), DEFAULT_AUDIO_MIXER)?;
    }

    if scaffold_csharp {
        let namespace = csharp_project_namespace(name);
        write_dotnet_global_json(project_dir)?;
        std::fs::write(
            project_dir.join(format!("assets/scripts/csharp/{}.csproj", namespace)),
            DEFAULT_CSPROJ.replace("{namespace}", &namespace),
        )?;
        std::fs::write(
            project_dir.join("assets/scripts/csharp/SampleBehaviour.cs"),
            DEFAULT_SAMPLE_BEHAVIOUR.replace("{namespace}", &namespace),
        )?;

        let project_guid = format!("{{{}}}", uuid::Uuid::new_v4().to_string().to_uppercase());
        let sln_content = DEFAULT_SLN
            .replace("{project_guid}", &project_guid)
            .replace("{project_name}", &namespace);
        let sln_name = format!("{}.sln", namespace);
        std::fs::write(project_dir.join(&sln_name), sln_content)?;
    }

    if has_physics3d_settings {
        std::fs::write(
            project_dir.join("settings/project/physics3d.acaciadata"),
            DEFAULT_PHYSICS3D,
        )?;
    }
    if has_physics2d_settings {
        std::fs::write(
            project_dir.join("settings/project/physics2d.acaciadata"),
            DEFAULT_PHYSICS2D,
        )?;
    }
    std::fs::write(
        project_dir.join("settings/project/render_layers.acaciadata"),
        DEFAULT_RENDER_LAYERS,
    )?;
    std::fs::write(
        project_dir.join("settings/project/collision.acaciadata"),
        DEFAULT_COLLISION,
    )?;
    std::fs::write(project_dir.join("settings/player/player.acaciadata"), DEFAULT_PLAYER)?;
    std::fs::write(
        project_dir.join("settings/player/persistence.acaciadata"),
        DEFAULT_PERSISTENCE,
    )?;
    std::fs::write(project_dir.join("settings/project/tags.acaciadata"), DEFAULT_TAGS)?;
    if !skip_git_init {
        init_git(project_dir)?;
    }

    Ok(())
}

#[cfg(test)]
#[path = "tests/scaffold/mod.rs"]
mod tests;
