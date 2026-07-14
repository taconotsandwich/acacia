use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use acacia_engine_packages::{managed_engine_package_defines, resolve_engine_packages};

mod asset_registry;
mod dotnet_project;
mod render_assets;
mod sample_templates;
mod templates;

#[cfg(test)]
use asset_registry::acaciadata_type;
use asset_registry::asset_registry_toml;
pub use asset_registry::ensure_default_material;
pub use dotnet_project::{
    collect_csprojs, csproj_assembly_name, ensure_csproj, ensure_sln,
    generate_directory_build_props, generate_project_audio_buses, resolve_entry_csproj,
    EntryProjectError,
};
use render_assets::{write_rendering_assets, RenderAssetIds};
pub use sample_templates::{bundled_template_presets, default_template_id, TemplatePreset};
use templates::*;

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    EnginePackages(#[from] acacia_engine_packages::EnginePackageError),

    #[error("{0}")]
    Other(String),
}

/// Paths to engine DLLs resolved at build/editor time.
/// Used to generate `Directory.Build.props` so `dotnet build` can find them.
pub struct EnginePaths {
    pub engine_dll: PathBuf,
    pub source_generator_dll: Option<PathBuf>,
    /// Path to the built `Acacia.Weaver.dll` host tool. When present,
    /// `Directory.Build.props` injects the IL weave target that runs it after
    /// compilation; when `None` (e.g. the tool has not been built yet at scaffold
    /// time) the target is omitted and a later `acacia build` regenerates the
    /// props with it wired in.
    pub weaver_dll: Option<PathBuf>,
}

/// Optional knobs for [`create_project`]. Use `ScaffoldOptions::default()` to
/// keep prior behavior; set fields to customize.
#[derive(Default)]
pub struct ScaffoldOptions<'a> {
    /// Overwrite the target directory if it already exists.
    pub force: bool,

    /// Bundled sample template to scaffold. `None` resolves to the first
    /// template from `samples/*` by `acacia-template.toml` order.
    pub template_id: Option<String>,

    /// Skip the `git init` step that the scaffold runs at the end. Useful for
    /// projects that already live inside another repo or shouldn't have their
    /// own.
    pub skip_git_init: bool,

    /// Paths to engine DLLs so `Directory.Build.props` can resolve them.
    pub engine_paths: Option<&'a EnginePaths>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupWorld {
    /// Seeded 3D startup world: a `Root` node with a `Camera` (`Camera3D`)
    /// and a `Directional Light` (`DirectionalLight3D`) child, so Play is
    /// never a black Game View (finding N1). Used when the package set
    /// includes `acacia-render3d`.
    Camera3D,

    /// Seeded 2D startup world: a `Root` node with a `Camera` (`Camera2D`)
    /// child. Used when the package set includes `acacia-render2d` but not
    /// `acacia-render3d`.
    Camera2D,

    /// Bare startup world: a `Root` node only, no camera or light. Used when
    /// the package set has neither `acacia-render2d` nor `acacia-render3d`,
    /// so no rendering package supplies the seeded camera/light components'
    /// descriptors.
    Empty3D,
}

#[derive(Default)]
pub struct PackageScaffoldOptions<'a> {
    pub force: bool,
    pub engine_packages: Vec<String>,
    pub skip_git_init: bool,
    pub engine_paths: Option<&'a EnginePaths>,
}

fn startup_world_for_packages(engine_packages: &[String]) -> StartupWorld {
    let has_render2d = engine_packages
        .iter()
        .any(|package| package == "acacia-render2d");
    let has_render3d = engine_packages
        .iter()
        .any(|package| package == "acacia-render3d");
    if has_render3d {
        StartupWorld::Camera3D
    } else if has_render2d {
        StartupWorld::Camera2D
    } else {
        StartupWorld::Empty3D
    }
}

fn manifest_for_packages(name: &str, engine_packages: &[String]) -> String {
    let enabled = engine_packages
        .iter()
        .map(|package| format!("  \"{package}\","))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r#"[project]
name = "{name}"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = [
{enabled}
]

[build]
startup_world = "assets/worlds/main.acacia"

[scripting]
runtime = "coreclr"
entry_assembly = "GameAssembly"
"#
    )
}

pub fn create_project(
    project_dir: &Path,
    name: &str,
    options: ScaffoldOptions<'_>,
) -> Result<(), ProjectError> {
    let ScaffoldOptions {
        force,
        template_id,
        skip_git_init,
        engine_paths,
    } = options;
    let template_id = match template_id {
        Some(id) => id,
        None => default_template_id()?,
    };
    let template = sample_templates::resolve_template(&template_id)?;
    create_project_from_sample(
        project_dir,
        name,
        force,
        &template,
        skip_git_init,
        engine_paths,
    )
}

fn create_project_from_sample(
    project_dir: &Path,
    name: &str,
    force: bool,
    template: &sample_templates::SampleTemplate,
    skip_git_init: bool,
    engine_paths: Option<&EnginePaths>,
) -> Result<(), ProjectError> {
    if project_dir.exists() {
        if !force {
            return Err(ProjectError::Other(format!(
                "directory '{}' already exists. Use --force to overwrite.",
                project_dir.display()
            )));
        }
        std::fs::remove_dir_all(project_dir)?;
    }

    copy_sample_tree(&template.source_dir, project_dir)?;
    finalize_sample_project(project_dir, name, template, engine_paths)?;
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
        if should_skip_sample_entry(&file_name) {
            continue;
        }
        let source = entry.path();
        let dest = dest_dir.join(&file_name);
        if source.is_dir() {
            copy_sample_dir(&source, &dest)?;
        } else {
            std::fs::copy(&source, &dest)?;
            let permissions = std::fs::metadata(&source)?.permissions();
            std::fs::set_permissions(&dest, permissions)?;
        }
    }
    Ok(())
}

fn should_skip_sample_entry(file_name: &OsStr) -> bool {
    matches!(
        file_name.to_str(),
        Some("acacia-template.toml" | ".git" | ".acacia-cache" | "target" | "build")
    )
}

fn finalize_sample_project(
    project_dir: &Path,
    name: &str,
    template: &sample_templates::SampleTemplate,
    engine_paths: Option<&EnginePaths>,
) -> Result<(), ProjectError> {
    debug_assert!(!template.source_project_name.trim().is_empty());
    std::fs::create_dir_all(project_dir.join(".acacia-cache"))?;
    rewrite_manifest_project_name(&project_dir.join("acacia.toml"), name)?;

    let namespace = to_pascal_case(name);
    if let Some(source_namespace) = template.source_namespace.as_deref() {
        rename_if_exists(
            &project_dir
                .join("assets/scripts")
                .join(format!("{source_namespace}.csproj")),
            &project_dir
                .join("assets/scripts")
                .join(format!("{namespace}.csproj")),
        )?;
        rename_if_exists(
            &project_dir.join(format!("{source_namespace}.sln")),
            &project_dir.join(format!("{namespace}.sln")),
        )?;
        rewrite_text_references(project_dir, source_namespace, &namespace)?;
    }

    if project_has_csharp(project_dir)? {
        if project_dir
            .join("settings/project/audio_mixer.toml")
            .is_file()
        {
            generate_project_audio_buses(project_dir, &namespace)?;
        }

        match engine_paths {
            Some(paths) => {
                let manifest = crate::manifest::ProjectManifest::load(project_dir)
                    .map_err(|err| ProjectError::Other(err.to_string()))?;
                let resolved_packages = manifest
                    .resolve_engine_packages()
                    .map_err(|err| ProjectError::Other(err.to_string()))?;
                let package_defines = managed_engine_package_defines(&resolved_packages);
                let entry_csproj = resolve_entry_csproj(
                    &project_dir.join("assets/scripts"),
                    manifest.scripting.entry_assembly.as_deref(),
                )
                .ok();
                generate_directory_build_props(
                    project_dir,
                    paths,
                    &package_defines,
                    entry_csproj.as_deref(),
                    &[],
                )?;
            }
            None => {
                tracing::warn!(
                    "Engine DLLs not found — Directory.Build.props not generated. \
                     The C# project will not build until engine DLLs are available. \
                     Re-open the project in the editor to auto-generate it."
                );
            }
        }
    }

    Ok(())
}

fn rewrite_manifest_project_name(manifest_path: &Path, name: &str) -> Result<(), ProjectError> {
    let text = std::fs::read_to_string(manifest_path)?;
    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| ProjectError::Other(format!("parse {}: {err}", manifest_path.display())))?;
    document["project"]["name"] = toml_edit::value(name);
    std::fs::write(manifest_path, document.to_string())?;
    Ok(())
}

fn rename_if_exists(source: &Path, dest: &Path) -> Result<(), ProjectError> {
    if source.exists() {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(source, dest)?;
    }
    Ok(())
}

fn rewrite_text_references(
    root: &Path,
    source: &str,
    replacement: &str,
) -> Result<(), ProjectError> {
    let mut entries = std::fs::read_dir(root)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            rewrite_text_references(&path, source, replacement)?;
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if text.contains(source) {
            std::fs::write(&path, text.replace(source, replacement))?;
        }
    }
    Ok(())
}

fn project_has_csharp(project_dir: &Path) -> Result<bool, ProjectError> {
    let scripts_dir = project_dir.join("assets/scripts");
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
    let git_init = std::process::Command::new("git")
        .arg("init")
        .arg(project_dir)
        .output();

    if let Ok(output) = git_init {
        if output.status.success() {
            let git_config_path = project_dir.join(".git/config");
            if git_config_path.exists() {
                let mut config = std::fs::read_to_string(&git_config_path)?;
                config.push_str("\n[include]\n    path = ../.gitconfig\n");
                std::fs::write(&git_config_path, config)?;
            }
        }
    }
    Ok(())
}

pub fn create_project_with_packages(
    project_dir: &Path,
    name: &str,
    options: PackageScaffoldOptions<'_>,
) -> Result<(), ProjectError> {
    let PackageScaffoldOptions {
        force,
        engine_packages,
        skip_git_init,
        engine_paths,
    } = options;
    let startup_world = startup_world_for_packages(&engine_packages);
    create_project_package_driven(
        project_dir,
        name,
        force,
        &engine_packages,
        startup_world,
        skip_git_init,
        engine_paths,
    )
}

fn create_project_package_driven(
    project_dir: &Path,
    name: &str,
    force: bool,
    engine_packages: &[String],
    startup_world: StartupWorld,
    skip_git_init: bool,
    engine_paths: Option<&EnginePaths>,
) -> Result<(), ProjectError> {
    let resolved_packages = resolve_engine_packages(engine_packages.iter().map(String::as_str))?;
    let package_defines = managed_engine_package_defines(&resolved_packages);

    if project_dir.exists() && !force {
        return Err(ProjectError::Other(format!(
            "directory '{}' already exists. Use --force to overwrite.",
            project_dir.display()
        )));
    }

    let tree_id = uuid::Uuid::new_v4();
    let root_id = uuid::Uuid::new_v4();
    let camera_id = uuid::Uuid::new_v4();
    let light_id = uuid::Uuid::new_v4();
    let has_render_assets = resolved_packages.contains("acacia-render");
    let has_input_settings = resolved_packages.contains("acacia-input");
    let has_audio_settings = resolved_packages.contains("acacia-audio");
    let has_physics3d_settings = resolved_packages.contains("acacia-physics3d");
    let has_physics2d_settings = resolved_packages.contains("acacia-physics2d");
    let has_terrain_settings = resolved_packages.contains("acacia-terrain");
    let scaffold_csharp = matches!(startup_world, StartupWorld::Camera3D);
    let render_ids = has_render_assets.then(RenderAssetIds::new);

    std::fs::create_dir_all(project_dir.join("assets/worlds"))?;
    if has_render_assets {
        std::fs::create_dir_all(project_dir.join("assets/materials"))?;
        std::fs::create_dir_all(project_dir.join("assets/rendering/features"))?;
        std::fs::create_dir_all(project_dir.join("assets/rendering/presets"))?;
    }
    std::fs::create_dir_all(project_dir.join(".acacia/hooks"))?;
    std::fs::create_dir_all(project_dir.join(".acacia-cache"))?;
    std::fs::create_dir_all(project_dir.join("settings/project"))?;
    std::fs::create_dir_all(project_dir.join("settings/user"))?;
    std::fs::create_dir_all(project_dir.join("settings/player"))?;
    if scaffold_csharp {
        std::fs::create_dir_all(project_dir.join("assets/scripts"))?;
    }

    std::fs::write(
        project_dir.join("acacia.toml"),
        manifest_for_packages(name, engine_packages),
    )?;
    std::fs::write(project_dir.join(".gitattributes"), DEFAULT_GITATTRIBUTES)?;
    std::fs::write(project_dir.join(".gitconfig"), DEFAULT_GITCONFIG)?;
    std::fs::write(project_dir.join(".gitignore"), DEFAULT_GITIGNORE)?;

    let hook_path = project_dir.join(".acacia/hooks/pre-commit");
    std::fs::write(&hook_path, DEFAULT_PRE_COMMIT)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook_path, std::fs::Permissions::from_mode(0o755))?;
    }

    let world_contents = match startup_world {
        StartupWorld::Camera3D => DEFAULT_WORLD_CAMERA3D
            .replace("{tree_id}", &tree_id.to_string())
            .replace("{root_id}", &root_id.to_string())
            .replace("{camera_id}", &camera_id.to_string())
            .replace("{light_id}", &light_id.to_string()),
        StartupWorld::Camera2D => DEFAULT_WORLD_CAMERA2D
            .replace("{tree_id}", &tree_id.to_string())
            .replace("{root_id}", &root_id.to_string())
            .replace("{camera_id}", &camera_id.to_string()),
        StartupWorld::Empty3D => DEFAULT_WORLD_EMPTY3D
            .replace("{tree_id}", &tree_id.to_string())
            .replace("{root_id}", &root_id.to_string()),
    };
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        world_contents,
    )?;

    let render_assets = if let Some(render_ids) = &render_ids {
        std::fs::write(
            project_dir.join("assets/materials/default.acaciadata"),
            DEFAULT_MATERIAL,
        )?;
        write_rendering_assets(project_dir, render_ids)?
    } else {
        Vec::new()
    };

    // Write the registry only after the .acaciadata files exist: the build's
    // content-group packer requires every .acaciadata entry to carry an
    // explicit type_name (the extension alone is ambiguous), which we read back
    // from each asset's own `type` header.
    std::fs::write(
        project_dir.join("assets.registry"),
        asset_registry_toml(project_dir, &render_assets)?,
    )?;

    let namespace = to_pascal_case(name);
    if scaffold_csharp {
        std::fs::write(
            project_dir.join(format!("assets/scripts/{}.csproj", namespace)),
            DEFAULT_CSPROJ.replace("{namespace}", &namespace),
        )?;
        std::fs::write(
            project_dir.join("assets/scripts/SampleBehaviour.cs"),
            DEFAULT_SAMPLE_BEHAVIOUR.replace("{namespace}", &namespace),
        )?;

        let project_guid = format!("{{{}}}", uuid::Uuid::new_v4().to_string().to_uppercase());
        let sln_content = DEFAULT_SLN
            .replace("{project_guid}", &project_guid)
            .replace("{project_name}", &namespace);
        let sln_name = format!("{}.sln", namespace);
        std::fs::write(project_dir.join(&sln_name), sln_content)?;

        let entry_csproj = project_dir.join(format!("assets/scripts/{}.csproj", namespace));
        match engine_paths {
            Some(paths) => generate_directory_build_props(
                project_dir,
                paths,
                &package_defines,
                Some(&entry_csproj),
                &[],
            )?,
            None => {
                tracing::warn!(
                    "Engine DLLs not found — Directory.Build.props not generated. \
                     The C# project will not build until engine DLLs are available. \
                     Re-open the project in the editor to auto-generate it."
                );
            }
        }
    }

    if has_physics3d_settings {
        std::fs::write(
            project_dir.join("settings/project/physics.acaciadata"),
            DEFAULT_PHYSICS,
        )?;
    }
    if has_physics2d_settings {
        std::fs::write(
            project_dir.join("settings/project/physics2d.acaciadata"),
            DEFAULT_PHYSICS2D,
        )?;
    }
    std::fs::write(
        project_dir.join("settings/project/layers.acaciadata"),
        DEFAULT_LAYERS,
    )?;
    if has_input_settings {
        std::fs::write(
            project_dir.join("settings/project/input.acaciadata"),
            DEFAULT_INPUT,
        )?;
    }
    if has_audio_settings {
        std::fs::write(
            project_dir.join("settings/project/audio_mixer.acaciadata"),
            DEFAULT_AUDIO_MIXER,
        )?;
    }
    // `audio_mixer.toml` drives the C# audio-bus generator. Only emit it when
    // C# scaffolding is enabled so render-only starter projects do not need dotnet.
    if scaffold_csharp && has_audio_settings {
        std::fs::write(
            project_dir.join("settings/project/audio_mixer.toml"),
            DEFAULT_AUDIO_MIXER_GRAPH,
        )?;
    }
    if has_terrain_settings {
        std::fs::write(
            project_dir.join("settings/project/terrain.acaciadata"),
            DEFAULT_TERRAIN,
        )?;
    }
    std::fs::write(
        project_dir.join("settings/player/player.acaciadata"),
        DEFAULT_PLAYER,
    )?;
    std::fs::write(
        project_dir.join("settings/player/persistence.acaciadata"),
        DEFAULT_PERSISTENCE,
    )?;
    std::fs::write(
        project_dir.join("settings/user/editor.acaciadata"),
        DEFAULT_EDITOR,
    )?;
    std::fs::write(
        project_dir.join("settings/project/rendering_2d.acaciadata"),
        DEFAULT_RENDERING_2D,
    )?;
    std::fs::write(
        project_dir.join("settings/project/sort_layers.acaciadata"),
        DEFAULT_SORT_LAYERS,
    )?;
    std::fs::write(
        project_dir.join("settings/project/tags.acaciadata"),
        DEFAULT_TAGS,
    )?;
    if let Some(render_ids) = &render_ids {
        std::fs::write(
            project_dir.join("settings/project/render_pipeline.acaciadata"),
            DEFAULT_RENDER_PIPELINE
                .replace("{renderer_id}", &render_ids.default_renderer.to_string()),
        )?;
    }
    if scaffold_csharp && has_audio_settings {
        generate_project_audio_buses(project_dir, &namespace)?;
    }

    if !skip_git_init {
        init_git(project_dir)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaffolded_registry_declares_acaciadata_type_names() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("typed-registry");

        create_project(&project, "typed-registry", ScaffoldOptions::default()).unwrap();

        let registry = std::fs::read_to_string(project.join("assets.registry")).unwrap();
        // Every registered .acaciadata asset must declare a type_name matching
        // its own `type` header, or `acacia build` rejects it while packing
        // content groups.
        let mut checked = 0;
        for entry in registry.split("[[assets]]").skip(1) {
            let path_line = entry
                .lines()
                .find(|l| l.trim_start().starts_with("path = "))
                .unwrap();
            let path = path_line.split('"').nth(1).unwrap();
            if !path.ends_with(".acaciadata") {
                continue;
            }
            let body = std::fs::read_to_string(project.join("assets").join(path)).unwrap();
            let expected = acaciadata_type(&body).unwrap();
            assert!(
                entry.contains(&format!("type_name = \"{expected}\"")),
                "registry entry for {path} missing type_name=\"{expected}\":\n{entry}"
            );
            checked += 1;
        }
        assert!(
            checked > 0,
            "expected at least one .acaciadata registry entry"
        );
    }

    #[test]
    fn creates_project_structure() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("test-project");

        create_project(&project_path, "test-project", ScaffoldOptions::default()).unwrap();

        assert!(project_path.join("acacia.toml").exists());
        assert!(project_path.join("assets.registry").exists());
        assert!(project_path.join(".gitattributes").exists());
        assert!(project_path.join(".gitconfig").exists());
        assert!(project_path.join(".gitignore").exists());
        assert!(project_path.join(".acacia/hooks/pre-commit").exists());
        assert!(project_path.join("assets/worlds/main.acacia").exists());
        assert!(project_path
            .join("assets/materials/default.acaciadata")
            .exists());
        assert!(project_path
            .join("assets/rendering/default_renderer.acaciadata")
            .exists());
        assert!(project_path
            .join("assets/rendering/features/shadow_csm.acaciadata")
            .exists());
        assert!(project_path
            .join("assets/rendering/features/tonemap.acaciadata")
            .exists());
        assert!(project_path.join(".acacia-cache").exists());
        assert!(project_path
            .join("settings/project/physics.acaciadata")
            .exists());
        assert!(project_path
            .join("settings/project/layers.acaciadata")
            .exists());
        assert!(project_path
            .join("settings/project/input.acaciadata")
            .exists());
        assert!(project_path
            .join("settings/project/audio_mixer.acaciadata")
            .exists());
        assert!(project_path
            .join("settings/project/audio_mixer.toml")
            .exists());
        assert!(project_path
            .join("settings/project/terrain.acaciadata")
            .exists());
        assert!(project_path
            .join("settings/player/player.acaciadata")
            .exists());
        assert!(project_path
            .join("settings/project/tags.acaciadata")
            .exists());
        assert!(project_path
            .join("settings/project/render_pipeline.acaciadata")
            .exists());
        assert!(project_path
            .join("assets/scripts/TestProject.csproj")
            .exists());
        assert!(project_path
            .join("assets/scripts/SampleBehaviour.cs")
            .exists());
        assert!(project_path
            .join("assets/scripts/ProjectAudioBuses.g.cs")
            .exists());
    }

    #[test]
    fn registry_paths_are_assets_dir_relative() {
        // The import pipeline registers assets by path relative to the
        // assets directory. A scaffold entry under a different spelling
        // ("assets/...") collides with the importer's entry by key, which
        // skips the type_name update and later fails `acacia build` for
        // every fresh project ("is .acaciadata but has no registry
        // type_name").
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("registry-test");

        create_project(&project_path, "registry-test", ScaffoldOptions::default()).unwrap();

        let registry = std::fs::read_to_string(project_path.join("assets.registry")).unwrap();
        let parsed: toml::Table = toml::from_str(&registry).unwrap();
        let assets = parsed["assets"].as_array().unwrap();
        assert!(!assets.is_empty());
        for asset in assets {
            let path = asset["path"].as_str().unwrap();
            assert!(
                !path.starts_with("assets/"),
                "registry path '{path}' must be relative to the assets directory"
            );
        }

        // The render pipeline settings reference the default renderer by the
        // pre-registered id; the registry entry must pair that id with the
        // assets-dir-relative path.
        let pipeline = std::fs::read_to_string(
            project_path.join("settings/project/render_pipeline.acaciadata"),
        )
        .unwrap();
        let pipeline: toml::Table = toml::from_str(&pipeline).unwrap();
        let renderer_id = pipeline["default_camera3d_renderer"].as_str().unwrap();
        assert!(assets.iter().any(|asset| {
            asset["path"].as_str() == Some("rendering/default_renderer.acaciadata")
                && asset["id"].as_str() == Some(renderer_id)
        }));
    }

    #[test]
    fn generated_project_audio_buses_match_default_graph() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("audio-bus-test");

        create_project(&project_path, "audio-bus-test", ScaffoldOptions::default()).unwrap();

        let content =
            std::fs::read_to_string(project_path.join("assets/scripts/ProjectAudioBuses.g.cs"))
                .unwrap();
        assert!(content.contains("namespace AudioBusTest.Scripts;"));
        assert!(content.contains("public static class ProjectAudioBuses"));
        assert!(content.contains("public static AudioBusId Music => new(1u);"));
        assert!(content.contains("public static AudioBus SfxBus => AudioMixer.GetBus(Sfx);"));
    }

    #[test]
    fn manifest_is_parseable() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("parse-test");

        create_project(&project_path, "parse-test", ScaffoldOptions::default()).unwrap();

        let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
        let startup = manifest
            .build
            .startup_world
            .as_deref()
            .expect("scaffold must write [build].startup_world");
        assert_eq!(startup, "assets/worlds/main.acacia");

        // The consumer's startup key resolves to the node file the scaffold
        // actually emitted: the scaffolded value is honored, not ignored.
        assert!(
            project_path.join(startup).is_file(),
            "[build].startup_world must point at a node file the scaffold wrote"
        );
    }

    #[test]
    fn scaffold_build_section_only_writes_consumed_keys() {
        // Regression: the scaffold used to emit `[build].targets` and
        // `[build].aot`, but `acacia build` derives target and AOT from CLI
        // flags and never reads those keys. Scaffolding them advertised
        // configuration the engine silently ignores. The only `[build]` key
        // the engine consumes is `startup_world`, so that is the only one the
        // scaffold writes.
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("build-keys");

        create_project(
            &project_path,
            "build-keys",
            ScaffoldOptions {
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let manifest = std::fs::read_to_string(project_path.join("acacia.toml")).unwrap();
        assert!(
            manifest.contains("startup_world = \"assets/worlds/main.acacia\""),
            "scaffold must keep the consumed [build].startup_world key"
        );
        assert!(
            !manifest.contains("targets ="),
            "scaffold must not write the ignored [build].targets key"
        );
        assert!(
            !manifest.contains("aot ="),
            "scaffold must not write the ignored [build].aot key"
        );
    }

    #[test]
    fn world_file_is_valid_toml() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("toml-test");

        create_project(&project_path, "toml-test", ScaffoldOptions::default()).unwrap();

        let content =
            std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
        let parsed: Result<toml::Value, _> = toml::from_str(&content);
        assert!(parsed.is_ok());
    }

    #[test]
    fn existing_dir_without_force_fails() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("existing");
        std::fs::create_dir_all(&project_path).unwrap();

        let result = create_project(&project_path, "existing", ScaffoldOptions::default());
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("--force"));
    }

    #[test]
    fn force_flag_allows_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("force-test");
        std::fs::create_dir_all(&project_path).unwrap();

        let result = create_project(
            &project_path,
            "force-test",
            ScaffoldOptions {
                force: true,
                ..Default::default()
            },
        );
        assert!(result.is_ok());
        assert!(project_path.join("acacia.toml").exists());
    }

    #[test]
    #[cfg(unix)]
    fn pre_commit_is_executable() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("perm-test");

        create_project(&project_path, "perm-test", ScaffoldOptions::default()).unwrap();

        let metadata = std::fs::metadata(project_path.join(".acacia/hooks/pre-commit")).unwrap();
        let mode = metadata.permissions().mode();
        assert!(mode & 0o111 != 0, "pre-commit should be executable");
    }

    #[test]
    fn gitattributes_has_merge_driver() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("git-test");

        create_project(&project_path, "git-test", ScaffoldOptions::default()).unwrap();

        let content = std::fs::read_to_string(project_path.join(".gitattributes")).unwrap();
        assert!(content.contains("*.acacia merge=acacia"));
    }

    #[test]
    fn gitconfig_has_merge_driver() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("gitconfig-test");

        create_project(&project_path, "gitconfig-test", ScaffoldOptions::default()).unwrap();

        let content = std::fs::read_to_string(project_path.join(".gitconfig")).unwrap();
        assert!(content.contains("acacia merge-tool %O %A %B %P"));
        assert!(content.contains("hooksPath = .acacia/hooks"));
    }

    #[test]
    fn settings_files_have_type_field() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("settings-test");

        create_project(&project_path, "settings-test", ScaffoldOptions::default()).unwrap();

        let physics =
            std::fs::read_to_string(project_path.join("settings/project/physics.acaciadata"))
                .unwrap();
        assert!(physics.starts_with("type = \"Physics3DSettings\""));

        let layers =
            std::fs::read_to_string(project_path.join("settings/project/layers.acaciadata"))
                .unwrap();
        assert!(layers.starts_with("type = \"LayerSettings\""));

        let render_pipeline = std::fs::read_to_string(
            project_path.join("settings/project/render_pipeline.acaciadata"),
        )
        .unwrap();
        assert!(render_pipeline.starts_with("type = \"AcaciaRenderPipelineAsset\""));
        assert!(render_pipeline.contains("default_camera3d_renderer = \""));

        let renderer = std::fs::read_to_string(
            project_path.join("assets/rendering/default_renderer.acaciadata"),
        )
        .unwrap();
        assert!(renderer.starts_with("type = \"AcaciaRenderer3DAsset\""));
        assert!(renderer.contains("feature_assets = ["));
    }

    #[test]
    fn creates_csharp_project() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("csharp-test");

        create_project(&project_path, "my-game", ScaffoldOptions::default()).unwrap();

        assert!(project_path.join("assets/scripts/MyGame.csproj").exists());
        assert!(project_path
            .join("assets/scripts/SampleBehaviour.cs")
            .exists());

        let csproj =
            std::fs::read_to_string(project_path.join("assets/scripts/MyGame.csproj")).unwrap();
        assert!(csproj.contains("<RootNamespace>MyGame</RootNamespace>"));
        assert!(
            !csproj.contains("engine.props"),
            ".csproj should not reference engine.props"
        );

        let cs = std::fs::read_to_string(project_path.join("assets/scripts/SampleBehaviour.cs"))
            .unwrap();
        assert!(cs.contains("namespace MyGame.Scripts;"));
        assert!(cs.contains("class SampleBehaviour"));
    }

    #[test]
    fn generates_directory_build_props_when_paths_provided() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("props-test");

        let engine_dll = dir.path().join("Acacia.Engine.dll");
        let generator_dll = dir.path().join("Acacia.SourceGenerator.dll");
        let weaver_dll = dir.path().join("Acacia.Weaver.dll");
        std::fs::write(&engine_dll, b"fake-dll").unwrap();
        std::fs::write(&generator_dll, b"fake-analyzer").unwrap();
        std::fs::write(&weaver_dll, b"fake-weaver").unwrap();

        let paths = EnginePaths {
            engine_dll: engine_dll.clone(),
            source_generator_dll: Some(generator_dll.clone()),
            weaver_dll: Some(weaver_dll.clone()),
        };

        create_project(
            &project_path,
            "props-test",
            ScaffoldOptions {
                engine_paths: Some(&paths),
                ..Default::default()
            },
        )
        .unwrap();

        let props_path = project_path.join("Directory.Build.props");
        assert!(props_path.exists());
        let content = std::fs::read_to_string(&props_path).unwrap();
        assert!(content.contains("Auto-generated by Acacia"));
        assert!(content.contains(&engine_dll.to_string_lossy().to_string()));
        assert!(content.contains(&generator_dll.to_string_lossy().to_string()));
        // The IL weave target is emitted when a weaver path is supplied, hooks
        // AfterTargets="Compile", and references the built weaver DLL.
        assert!(
            content.contains("Name=\"AcaciaWeaveAssembly\""),
            "Directory.Build.props must emit the weave target when a weaver is provided"
        );
        assert!(content.contains("AfterTargets=\"Compile\""));
        assert!(content.contains(&weaver_dll.to_string_lossy().to_string()));
        // The import-weave target is emitted alongside it: it retargets referenced
        // prebuilt game-library DLLs to weaved copies before the compiler and
        // copy-local staging consume them.
        assert!(
            content.contains("Name=\"AcaciaImportWeaveReferences\""),
            "Directory.Build.props must emit the import-weave target when a weaver is provided"
        );
        assert!(content.contains("AfterTargets=\"ResolveAssemblyReferences\""));
        assert!(content.contains("--import-references"));
        assert!(content.contains("--metadata-out"));
        assert!(!content.contains("'%(ReferencePath.HintPath)' != ''"));
        assert!(content.contains("Name=\"AcaciaWriteMetadataAssemblyList\""));
        assert!(content.contains("$(AcaciaMetadataAssemblyList)"));
        assert!(content.contains("<_AcaciaMetadataAssembly Include=\"$(TargetPath)\" />"));
        assert!(content.contains("ReferenceSourceTarget)' == 'ProjectReference"));
        assert!(content.contains("Filename)' != 'Acacia.Engine'"));
        assert!(content.contains("@(_AcaciaImportMetadata)"));
        assert!(content.contains(&format!(
            "Inputs=\"@(IntermediateAssembly);{}\"",
            weaver_dll.to_string_lossy()
        )));
        // The build-output redirect is emitted unconditionally now that the
        // engine is native-only.
        assert!(
            content.contains("<BaseOutputPath>"),
            "Directory.Build.props must redirect BaseOutputPath"
        );
        assert!(
            !content.contains("AcaciaBrowserWasm"),
            "native-only props must not reference AcaciaBrowserWasm"
        );
    }

    #[test]
    fn rebuilt_weaver_invalidates_the_incremental_weave_marker() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("weaver-input-test");
        std::fs::create_dir_all(&project_path).unwrap();
        let engine_dll = dir.path().join("Acacia.Engine.dll");
        let weaver_dll = dir.path().join("Acacia.Weaver.dll");
        std::fs::write(&engine_dll, b"engine").unwrap();
        std::fs::write(&weaver_dll, b"weaver-v1").unwrap();
        let paths = EnginePaths {
            engine_dll,
            source_generator_dll: None,
            weaver_dll: Some(weaver_dll.clone()),
        };

        generate_directory_build_props(&project_path, &paths, "", None, &[]).unwrap();
        let content = std::fs::read_to_string(project_path.join("Directory.Build.props")).unwrap();

        assert!(content.contains(&format!(
            "Inputs=\"@(IntermediateAssembly);{}\"",
            weaver_dll.to_string_lossy()
        )));
        assert!(
            content.contains("Outputs=\"@(IntermediateAssembly-&gt;'%(FullPath).acaciaweaved')\"")
        );
    }

    #[test]
    fn managed_package_projects_are_modules_in_the_single_entry_graph() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("package-reference-test");
        std::fs::create_dir_all(&project_path).unwrap();
        let engine_dll = dir.path().join("Acacia.Engine.dll");
        let weaver_dll = dir.path().join("Acacia.Weaver.dll");
        let entry_csproj = project_path.join("Game.csproj");
        let package_csproj = dir.path().join("PackageScripts.csproj");
        for path in [&engine_dll, &weaver_dll, &entry_csproj, &package_csproj] {
            std::fs::write(path, b"fixture").unwrap();
        }
        let paths = EnginePaths {
            engine_dll,
            source_generator_dll: None,
            weaver_dll: Some(weaver_dll),
        };

        generate_directory_build_props(
            &project_path,
            &paths,
            "",
            Some(&entry_csproj),
            std::slice::from_ref(&package_csproj),
        )
        .unwrap();
        let content = std::fs::read_to_string(project_path.join("Directory.Build.props")).unwrap();

        assert!(content.contains(&format!(
            "<PropertyGroup Condition=\"'$(MSBuildProjectFullPath)' == '{}'\">",
            entry_csproj.canonicalize().unwrap().display()
        )));
        assert!(content.contains("<ItemGroup Condition=\"'$(AcaciaEntryAssembly)' == 'true'\">"));
        assert!(content.contains(&format!(
            "<ProjectReference Include=\"{}\" />",
            package_csproj.display()
        )));
        assert!(content.contains("<_AcaciaMetadataAssembly Include=\"$(TargetPath)\" />"));
        assert!(content.contains("ReferenceSourceTarget)' == 'ProjectReference"));
        assert!(content.contains("Filename)' != 'Acacia.Engine'"));
    }

    #[test]
    fn creates_sln_file() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("sln-test");
        create_project(&project_path, "my-game", ScaffoldOptions::default()).unwrap();

        let sln_path = project_path.join("MyGame.sln");
        assert!(sln_path.exists(), ".sln file should exist");

        let content = std::fs::read_to_string(&sln_path).unwrap();
        assert!(content.contains("MyGame.csproj"));
        assert!(content.contains("FAE04EC0-301F-11D3-BF4B-00C04F79EFBC"));
    }

    #[test]
    fn template_2d_writes_engine_packages() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("template-2d");

        create_project(
            &project_path,
            "template-2d",
            ScaffoldOptions {
                template_id: Some("2d".to_string()),
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let manifest = std::fs::read_to_string(project_path.join("acacia.toml")).unwrap();
        assert!(
            manifest.contains("[engine.packages]"),
            "2D manifest must include [engine.packages] section"
        );
        assert!(
            manifest.contains("\"acacia-render2d\""),
            "2D manifest must opt into acacia-render2d"
        );
        assert!(
            manifest.contains("\"acacia-navigation2d\""),
            "2D manifest must opt into acacia-navigation2d"
        );
        assert!(
            !manifest.contains("[plugins]"),
            "2D manifest must not write removed [plugins] section"
        );
    }

    #[test]
    fn template_2d_world_has_camera2d_node() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("template-2d-world");

        create_project(
            &project_path,
            "template-2d-world",
            ScaffoldOptions {
                template_id: Some("2d".to_string()),
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let world =
            std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
        assert!(
            world.contains("[node.transform_2d]"),
            "2D world must use a 2D transform"
        );
        assert!(
            world.contains("[node.components.Camera2D]"),
            "2D world must contain a Camera2D component"
        );

        let parsed: Result<toml::Value, _> = toml::from_str(&world);
        assert!(parsed.is_ok(), "2D world must parse as valid TOML");
    }

    #[test]
    fn template_default_world_has_camera3d_node() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("template-default-world");

        create_project(
            &project_path,
            "template-default-world",
            ScaffoldOptions {
                template_id: Some("3d".to_string()),
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let world =
            std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
        assert!(
            world.contains("[node.transform_3d]"),
            "default 3D world must use a 3D transform"
        );
        assert!(
            world.contains("[node.components.Camera3D]"),
            "default 3D world must contain a Camera3D component so Play is not \
             a black Game View (finding N1)"
        );
        assert!(
            world.contains("[node.components.DirectionalLight3D]"),
            "default 3D world must seed a directional light"
        );

        let parsed: Result<toml::Value, _> = toml::from_str(&world);
        assert!(parsed.is_ok(), "default 3D world must parse as valid TOML");
    }

    #[test]
    fn template_2d_skips_csharp_scaffolding() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("template-2d-no-cs");

        create_project(
            &project_path,
            "template-2d-no-cs",
            ScaffoldOptions {
                template_id: Some("2d".to_string()),
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        assert!(
            !project_path
                .join("assets/scripts/Template2dNoCs.csproj")
                .exists(),
            "2D template must not emit a .csproj"
        );
        assert!(
            !project_path
                .join("assets/scripts/SampleBehaviour.cs")
                .exists(),
            "2D template must not emit SampleBehaviour.cs"
        );
        assert!(
            !project_path.join("Template2dNoCs.sln").exists(),
            "2D template must not emit a .sln"
        );
        assert!(
            !project_path
                .join("assets/scripts/ProjectAudioBuses.g.cs")
                .exists(),
            "2D template must not emit ProjectAudioBuses.g.cs (no dotnet dep)"
        );
        assert!(
            !project_path
                .join("settings/project/audio_mixer.toml")
                .exists(),
            "2D template must not emit audio_mixer.toml (the C# bus generator's input)"
        );
        assert!(
            !project_path.join("Directory.Build.props").exists(),
            "2D template must not write Directory.Build.props"
        );
    }

    #[test]
    fn template_2d_manifest_parses_with_engine_packages() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("template-2d-parse");

        create_project(
            &project_path,
            "template-2d-parse",
            ScaffoldOptions {
                template_id: Some("2d".to_string()),
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
        let packages = manifest.resolve_engine_packages().unwrap();
        assert!(packages.contains("acacia-core"));
        assert!(!packages.contains("acacia-editor"));
        assert!(packages.contains("acacia-render"));
        assert!(packages.contains("acacia-render2d"));
        assert!(packages.contains("acacia-navigation2d"));
        assert!(!packages.contains("acacia-render3d"));
    }

    #[test]
    fn package_driven_empty_scaffold_writes_bare_project_without_optional_assets() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("package-driven-core");

        create_project_with_packages(
            &project_path,
            "package-driven-core",
            PackageScaffoldOptions {
                engine_packages: Vec::new(),
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
        assert!(
            manifest.engine.packages.enabled.is_empty(),
            "core template must not seed optional project packages"
        );
        let packages = manifest.resolve_engine_packages().unwrap();
        assert!(packages.contains("acacia-core"));
        assert!(!packages.contains("acacia-editor"));
        assert!(!packages.contains("acacia-render"));
        assert!(!packages.contains("acacia-platform-build"));

        let world =
            std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
        assert!(world.contains("name = \"Root\""));
        assert!(!world.contains("[node.components.Camera"));
        assert!(!world.contains("[node.components.DirectionalLight3D]"));

        let registry = std::fs::read_to_string(project_path.join("assets.registry")).unwrap();
        assert!(
            registry.trim().is_empty(),
            "core template must not pre-register render/material/script assets"
        );
        assert!(!project_path.join("assets/materials").exists());
        assert!(!project_path.join("assets/rendering").exists());
        assert!(!project_path.join("assets/scripts").exists());
        assert!(!project_path
            .join("settings/project/render_pipeline.acaciadata")
            .exists());
        assert!(!project_path
            .join("settings/project/input.acaciadata")
            .exists());
        assert!(!project_path
            .join("settings/project/audio_mixer.acaciadata")
            .exists());
        assert!(!project_path
            .join("settings/project/physics.acaciadata")
            .exists());
        assert!(!project_path
            .join("settings/project/physics2d.acaciadata")
            .exists());
        assert!(!project_path
            .join("settings/project/terrain.acaciadata")
            .exists());
    }

    #[test]
    fn package_driven_scaffold_writes_selected_packages_and_camera2d_world() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("package-driven-2d");
        let engine_packages = vec![
            "acacia-input".to_string(),
            "acacia-render2d".to_string(),
            "acacia-ui".to_string(),
            "acacia-camera".to_string(),
            "acacia-platform-macos".to_string(),
        ];

        create_project_with_packages(
            &project_path,
            "package-driven-2d",
            PackageScaffoldOptions {
                engine_packages: engine_packages.clone(),
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
        let world =
            std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();

        assert_eq!(manifest.engine.packages.enabled, engine_packages);
        assert!(world.contains("[node.components.Camera2D]"));
        assert!(world.contains("[node.transform_2d]"));
    }

    #[test]
    fn package_driven_scaffold_writes_managed_package_defines() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("package-defines");
        let engine_dll = dir.path().join("Acacia.Engine.dll");
        let generator_dll = dir.path().join("Acacia.SourceGenerator.dll");
        std::fs::write(&engine_dll, b"engine").unwrap();
        std::fs::write(&generator_dll, b"generator").unwrap();
        let paths = EnginePaths {
            engine_dll,
            source_generator_dll: Some(generator_dll),
            weaver_dll: None,
        };

        create_project_with_packages(
            &project_path,
            "package-defines",
            PackageScaffoldOptions {
                engine_packages: vec![
                    "acacia-input".to_string(),
                    "acacia-render2d".to_string(),
                    "acacia-render3d".to_string(),
                    "acacia-ui".to_string(),
                ],
                engine_paths: Some(&paths),
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let content = std::fs::read_to_string(project_path.join("Directory.Build.props")).unwrap();
        assert!(content.contains("<AcaciaEnginePackageDefines>"));
        assert!(content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_INPUT"));
        assert!(content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER"));
        assert!(content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER2D"));
        assert!(content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER3D"));
        assert!(content.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
        assert!(content.contains(
            "<DefineConstants>$(DefineConstants);$(AcaciaEnginePackageDefines)</DefineConstants>"
        ));
    }

    #[test]
    fn package_driven_scaffold_rejects_required_package_selection() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("package-driven-reject");

        let err = create_project_with_packages(
            &project_path,
            "package-driven-reject",
            PackageScaffoldOptions {
                engine_packages: vec!["acacia-core".to_string()],
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap_err();

        assert!(matches!(err, ProjectError::EnginePackages(_)));
    }

    #[test]
    fn skip_git_init_does_not_create_git_dir() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("no-git");

        create_project(
            &project_path,
            "no-git",
            ScaffoldOptions {
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        assert!(
            !project_path.join(".git").exists(),
            "skip_git_init must prevent .git/ creation"
        );
    }

    #[test]
    fn default_template_writes_3d_engine_packages_without_plugins_section() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("default-tmpl");

        create_project(
            &project_path,
            "default-tmpl",
            ScaffoldOptions {
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let manifest = std::fs::read_to_string(project_path.join("acacia.toml")).unwrap();
        assert!(
            !manifest.contains("[plugins]"),
            "default manifest must not write removed [plugins] section"
        );
        assert!(
            manifest.contains("[engine.packages]"),
            "default manifest must write [engine.packages]"
        );
        assert!(
            manifest.contains("\"acacia-render3d\""),
            "default manifest must opt into acacia-render3d"
        );

        let parsed = crate::manifest::ProjectManifest::load(&project_path).unwrap();
        let packages = parsed.resolve_engine_packages().unwrap();
        assert!(packages.contains("acacia-render"));
        assert!(packages.contains("acacia-render3d"));
        assert!(!packages.contains("acacia-render2d"));
    }

    #[test]
    fn package_driven_scaffold_with_no_rendering_packages_writes_empty3d_world() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("package-driven-empty");

        create_project_with_packages(
            &project_path,
            "package-driven-empty",
            PackageScaffoldOptions {
                engine_packages: vec!["acacia-storage".to_string()],
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let world =
            std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
        assert!(
            world.contains("[node.transform_3d]") || !world.contains("[node.transform_2d]"),
            "world without a rendering package must not use a 2D transform"
        );
        assert!(
            !world.contains("[node.components.Camera3D]"),
            "world without acacia-render3d must not seed a Camera3D component"
        );
        assert!(
            !world.contains("[node.components.Camera2D]"),
            "world without acacia-render2d must not seed a Camera2D component"
        );
        assert!(
            !world.contains("[node.components.DirectionalLight3D]"),
            "world without acacia-render3d must not seed a DirectionalLight3D component"
        );

        let parsed: Result<toml::Value, _> = toml::from_str(&world);
        assert!(parsed.is_ok(), "empty 3D world must parse as valid TOML");
    }

    #[test]
    fn package_driven_scaffold_with_render3d_packages_writes_camera3d_world() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("package-driven-3d");

        create_project_with_packages(
            &project_path,
            "package-driven-3d",
            PackageScaffoldOptions {
                engine_packages: vec!["acacia-render3d".to_string()],
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let world =
            std::fs::read_to_string(project_path.join("assets/worlds/main.acacia")).unwrap();
        assert!(world.contains("[node.components.Camera3D]"));
        assert!(world.contains("[node.components.DirectionalLight3D]"));
    }

    #[test]
    fn no_template_id_resolves_to_the_default_3d_preset() {
        let dir = tempfile::tempdir().unwrap();
        let default_path = dir.path().join("no-template-id");
        let explicit_path = dir.path().join("explicit-3d");

        create_project(
            &default_path,
            "no-template-id",
            ScaffoldOptions {
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();
        create_project(
            &explicit_path,
            "explicit-3d",
            ScaffoldOptions {
                template_id: Some("3d".to_string()),
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let default_manifest = crate::manifest::ProjectManifest::load(&default_path).unwrap();
        let explicit_manifest = crate::manifest::ProjectManifest::load(&explicit_path).unwrap();
        assert_eq!(
            default_manifest.engine.packages.enabled, explicit_manifest.engine.packages.enabled,
            "template_id: None must scaffold the same package set as Some(\"3d\")"
        );

        let default_world =
            std::fs::read_to_string(default_path.join("assets/worlds/main.acacia")).unwrap();
        let explicit_world =
            std::fs::read_to_string(explicit_path.join("assets/worlds/main.acacia")).unwrap();
        assert!(default_world.contains("[node.components.Camera3D]"));
        assert!(explicit_world.contains("[node.components.Camera3D]"));
    }

    #[test]
    fn create_project_rejects_an_unknown_template_id() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("unknown-template");

        let err = create_project(
            &project_path,
            "unknown-template",
            ScaffoldOptions {
                template_id: Some("does-not-exist".to_string()),
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap_err();

        let message = err.to_string();
        assert!(
            message.contains("does-not-exist"),
            "error must name the unknown template: {message}"
        );
        assert!(
            message.contains("3d") && message.contains("2d"),
            "error must list the valid template ids: {message}"
        );
    }

    #[test]
    fn gitignore_excludes_cache_and_build_and_directory_build_props() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("ignore-test");

        create_project(&project_path, "ignore-test", ScaffoldOptions::default()).unwrap();

        let content = std::fs::read_to_string(project_path.join(".gitignore")).unwrap();
        assert!(content.contains(".acacia-cache/"));
        assert!(content.contains("build/"));
        assert!(content.contains("Directory.Build.props"));
    }

    #[test]
    fn ensure_csproj_creates_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("ensure-csproj");
        std::fs::create_dir_all(&project_path).unwrap();

        let path = ensure_csproj(&project_path, "my-game").unwrap();
        assert!(path.exists());

        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("<RootNamespace>MyGame</RootNamespace>"));

        // SampleBehaviour.cs should also be created
        assert!(project_path
            .join("assets/scripts/SampleBehaviour.cs")
            .exists());
    }

    #[test]
    fn ensure_csproj_noop_when_exists() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("ensure-noop");
        let scripts_dir = project_path.join("assets/scripts");
        std::fs::create_dir_all(&scripts_dir).unwrap();

        let csproj_path = scripts_dir.join("MyGame.csproj");
        std::fs::write(&csproj_path, "<Project>custom</Project>").unwrap();

        let path = ensure_csproj(&project_path, "my-game").unwrap();
        assert_eq!(path, csproj_path);

        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(content, "<Project>custom</Project>");
    }

    #[test]
    fn ensure_sln_creates_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("ensure-sln");
        std::fs::create_dir_all(&project_path).unwrap();

        let path = ensure_sln(&project_path, "my-game").unwrap();
        assert!(path.exists());
        assert_eq!(path.file_name().unwrap(), "MyGame.sln");

        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("MyGame.csproj"));
    }

    #[test]
    fn ensure_sln_finds_existing() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("ensure-sln-exists");
        std::fs::create_dir_all(&project_path).unwrap();

        let existing = project_path.join("Custom.sln");
        std::fs::write(&existing, "existing sln").unwrap();

        let path = ensure_sln(&project_path, "my-game").unwrap();
        assert_eq!(path, existing);

        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(content, "existing sln");
    }
}
