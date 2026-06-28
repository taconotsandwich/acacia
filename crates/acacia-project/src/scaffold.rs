use std::path::{Path, PathBuf};

use acacia_engine_packages::{
    managed_engine_package_defines, resolve_engine_packages, DEFAULT_3D_PACKAGES, GAME_2D_PACKAGES,
};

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
}

/// Which scaffold variant to emit. The variant controls the contents of
/// `acacia.toml`'s `[engine.packages]` section and the startup world shape.
/// Other scaffolded files are shared across templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Template {
    /// 3D-flavored default: empty `Root` node and 3D rendering package set.
    #[default]
    Default,

    /// 2D-flavored: 2D rendering, physics, UI, input, audio, animation, camera,
    /// navigation, and storage packages. The startup world contains a `Camera2D`
    /// node ready to render.
    Game2D,
}

/// Optional knobs for [`create_project`]. Use `ScaffoldOptions::default()` to
/// keep prior behavior; set fields to customize.
#[derive(Default)]
pub struct ScaffoldOptions<'a> {
    /// Overwrite the target directory if it already exists.
    pub force: bool,

    /// Which template variant to scaffold.
    pub template: Template,

    /// Skip the `git init` step that the scaffold runs at the end. Useful for
    /// projects that already live inside another repo or shouldn't have their
    /// own.
    pub skip_git_init: bool,

    /// Paths to engine DLLs so `Directory.Build.props` can resolve them.
    pub engine_paths: Option<&'a EnginePaths>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupWorld {
    Empty3D,
    Camera2D,
}

#[derive(Default)]
pub struct PackageScaffoldOptions<'a> {
    pub force: bool,
    pub engine_packages: Vec<String>,
    pub skip_git_init: bool,
    pub engine_paths: Option<&'a EnginePaths>,
}

const DEFAULT_GITATTRIBUTES: &str = "*.acacia merge=acacia\n";

const DEFAULT_GITCONFIG: &str = r#"[merge "acacia"]
    name = Acacia node merge driver
    driver = acacia merge-tool %O %A %B %P
    recursive = binary

[core]
    hooksPath = .acacia/hooks
"#;

const DEFAULT_GITIGNORE: &str =
    ".acacia-cache/\n.acacia-packages/\nbuild/\nDirectory.Build.props\nacacia.local.toml\n";

const DEFAULT_CSPROJ: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net10.0</TargetFramework>
    <AssemblyName>GameAssembly</AssemblyName>
    <RootNamespace>{namespace}</RootNamespace>
    <Nullable>enable</Nullable>
    <ImplicitUsings>enable</ImplicitUsings>
    <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
  </PropertyGroup>
</Project>
"#;

const DEFAULT_SAMPLE_BEHAVIOUR: &str = r#"using Acacia.Engine;

namespace {namespace}.Scripts;

public class SampleBehaviour : AcaciaScript, IStart, IUpdate
{
    public void Start()
    {
    }

    public void Update()
    {
    }
}
"#;

const DEFAULT_PRE_COMMIT: &str = r#"#!/bin/sh
# Acacia pre-commit hook: validate node files before committing.

if ! command -v acacia >/dev/null 2>&1; then
    echo "error: 'acacia' CLI not found. Install it to commit node files."
    echo "       https://github.com/acacia-engine/acacia"
    exit 1
fi

exit_code=0
for file in $(git diff --cached --name-only --diff-filter=ACM | grep '\.acacia$'); do
    if ! acacia merge-tool "$file" "$file" "$file" 2>/dev/null; then
        echo "error: node file failed validation: $file"
        exit_code=1
    fi
done

exit $exit_code
"#;

const DEFAULT_NODE_TREE: &str = r#"[node_file]
id = "{tree_id}"
name = "main"
format_version = 1

[[node]]
id = "{root_id}"
name = "Root"
dimension = "3d"
"#;

/// 2D-flavored startup world. One `Root` node and one `Camera` node, both
/// carrying `LocalTransform2D` and explicit `dimension = "2d"` so the loader
/// treats the whole tree as 2D. Background color is a dark blue-gray so a
/// freshly scaffolded project shows it's rendering even before any sprite is
/// added.
const DEFAULT_NODE_TREE_2D: &str = r#"[node_file]
id = "{tree_id}"
name = "main"
format_version = 1

[[node]]
id = "{root_id}"
name = "Root"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "{camera_id}"
name = "Camera"
parent = "{root_id}"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Camera2D]
Zoom = 1.0
BackgroundR = 0.08
BackgroundG = 0.10
BackgroundB = 0.14
BackgroundA = 1.0
Priority = 0
"#;

const DEFAULT_SLN: &str = "\u{feff}\r\nMicrosoft Visual Studio Solution File, Format Version 12.00\r\n# Visual Studio Version 17\r\nVisualStudioVersion = 17.0.31903.59\r\nMinimumVisualStudioVersion = 10.0.40219.1\r\nProject(\"{FAE04EC0-301F-11D3-BF4B-00C04F79EFBC}\") = \"{project_name}\", \"assets\\scripts\\{project_name}.csproj\", \"{project_guid}\"\r\nEndProject\r\nGlobal\r\n\tGlobalSection(SolutionConfigurationPlatforms) = preSolution\r\n\t\tDebug|Any CPU = Debug|Any CPU\r\n\t\tRelease|Any CPU = Release|Any CPU\r\n\tEndGlobalSection\r\n\tGlobalSection(ProjectConfigurationPlatforms) = postSolution\r\n\t\t{project_guid}.Debug|Any CPU.ActiveCfg = Debug|Any CPU\r\n\t\t{project_guid}.Debug|Any CPU.Build.0 = Debug|Any CPU\r\n\t\t{project_guid}.Release|Any CPU.ActiveCfg = Release|Any CPU\r\n\t\t{project_guid}.Release|Any CPU.Build.0 = Release|Any CPU\r\n\tEndGlobalSection\r\nEndGlobal\r\n";

const DEFAULT_MATERIAL: &str = r#"type = "acacia.material.unlit"

base_color = [1.0, 1.0, 1.0, 1.0]
alpha_mode = "opaque"
"#;

const DEFAULT_PHYSICS: &str = r#"type = "Physics3DSettings"
gravity = [0.0, -9.81, 0.0]
fixed_timestep = 0.016666
velocity_iterations = 4
stabilization_iterations = 1
ccd_enabled = true
sleep_linear_threshold = 0.1
sleep_angular_threshold = 0.1
sleep_time_threshold = 2.0
default_friction = 0.5
default_restitution = 0.0
friction_combine = "average"
restitution_combine = "average"
"#;

const DEFAULT_PHYSICS2D: &str = r#"type = "Physics2DSettings"
gravity = [0.0, -9.81]
fixed_timestep = 0.016666
velocity_iterations = 4
stabilization_iterations = 1
ccd_enabled = true
sleep_linear_threshold = 0.1
sleep_angular_threshold = 0.1
sleep_time_threshold = 2.0
default_friction = 0.5
default_restitution = 0.0
friction_combine = "average"
restitution_combine = "average"
"#;

const DEFAULT_LAYERS: &str = r#"type = "LayerSettings"
layer_names = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,"
collision_matrix_3d = [4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295]
collision_matrix_2d = [4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295]
"#;

const DEFAULT_INPUT: &str = r#"type = "InputSettings"
default_scheme = "KeyboardMouse"
log_capacity = 120
"#;

const DEFAULT_AUDIO_MIXER: &str = r#"type = "AudioMixerSettings"
sample_rate = 48000
buffer_size = 512
physical_voices = 64
virtual_voices = 512
speed_of_sound = 343.0
"#;

const DEFAULT_AUDIO_MIXER_GRAPH: &str = r#"[[buses]]
name = "Master"
id = 0
volume_db = 0.0

[[buses]]
name = "Music"
id = 1
parent = "Master"
volume_db = 0.0

[[buses]]
name = "SFX"
id = 2
parent = "Master"
volume_db = 0.0

[[buses]]
name = "Voice"
id = 3
parent = "Master"
volume_db = 0.0

[[buses]]
name = "UI"
id = 4
parent = "Master"
volume_db = 0.0
"#;

const DEFAULT_TERRAIN: &str = r#"type = "TerrainSettings"
grid_size_x = 4
grid_size_y = 4
tile_world_size = 256.0
height_range_min = 0.0
height_range_max = 600.0
heightmap_resolution = 513
splatmap_resolution = 512
heightmap_format = "R16Unorm"
clipmap_base_resolution = 64
collision_resolution = 129
max_material_layers = 16
streaming_load_distance = 2
streaming_unload_distance = 3
"#;

const DEFAULT_PLAYER: &str = r#"type = "PlayerSettings"
default_width = 1920
default_height = 1080
fullscreen_mode = "windowed"
resizable = true
vsync = true
target_frame_rate = -1
run_in_background = true
color_space = "linear"
default_cursor_visible = true
default_cursor_lock_mode = "none"
"#;

const DEFAULT_TAGS: &str = r#"type = "TagSettings"
tags = ["Untagged", "Player", "Enemy", "MainCamera", "GameController", "Respawn", "Finish", "EditorOnly"]
"#;

const DEFAULT_RENDER_PIPELINE: &str = r#"type = "AcaciaRenderPipelineAsset"
default_renderer = "{renderer_id}"
"#;

const DEFAULT_RENDERER: &str = r#"type = "AcaciaRendererAsset"
# The runtime pipeline is the plugin-assembled deferred shape, so rendering_path
# MUST be 2 (Deferred): any other value is a loud startup error until path
# selection is wired to reshape the pipeline. The feature_assets below merge onto
# that baseline (matching passes replace in place; ui_overlay adds).
rendering_path = 2
render_scale = 1.0
hdr_format = 0
ldr_format = 0
depth_format = 0
sample_count = 1
feature_assets = [{feature_assets}]
"#;

const SAMPLE_FORWARD_PLUS_RENDERER: &str = r#"type = "AcaciaRendererAsset"
rendering_path = 1
render_scale = 1.0
hdr_format = 0
ldr_format = 0
depth_format = 0
sample_count = 1
feature_assets = [{feature_assets}]
"#;

const SAMPLE_DEFERRED_RENDERER: &str = r#"type = "AcaciaRendererAsset"
rendering_path = 2
render_scale = 1.0
hdr_format = 0
ldr_format = 0
depth_format = 0
sample_count = 1
feature_assets = [{feature_assets}]
"#;

const DEFAULT_SHADOW_FEATURE: &str = r#"type = "AcaciaShadowFeature"
order = 0
atlas_size = 2048
cascade_count = 4
max_distance = 100.0
depth_bias = 0.005
slope_bias = 1.5
cascade_split_lambda = 0.5
quality = 1
"#;

const DEFAULT_OPAQUE_FEATURE: &str = r#"type = "AcaciaOpaqueFeature"
order = 1
"#;

const SAMPLE_FORWARD_PLUS_FEATURE: &str = r#"type = "AcaciaForwardPlusLightingFeature"
order = 1
tile_size = 16
cluster_count_z = 24
max_lights_per_cluster = 64
"#;

const DEFAULT_SKYBOX_FEATURE: &str = r#"type = "AcaciaSkyboxFeature"
order = 2
"#;

const DEFAULT_TONEMAP_FEATURE: &str = r#"type = "AcaciaTonemapFeature"
order = 3
exposure = 1.0
contrast = 1.0
"#;

const DEFAULT_UI_OVERLAY_FEATURE: &str = r#"type = "AcaciaUiOverlayFeature"
order = 4
"#;

const DEFAULT_COMPOSITE_FEATURE: &str = r#"type = "AcaciaCompositeFeature"
order = 5
"#;

const SAMPLE_GBUFFER_FEATURE: &str = r#"type = "AcaciaGBufferFeature"
order = 1
"#;

const SAMPLE_DEPTH_COPY_FEATURE: &str = r#"type = "AcaciaDepthCopyFeature"
order = 2
"#;

const SAMPLE_DECAL_FEATURE: &str = r#"type = "AcaciaDecalFeature"
enabled = false
order = 3
"#;

const SAMPLE_SSAO_FEATURE: &str = r#"type = "AcaciaSsaoFeature"
order = 4
radius = 0.5
bias = 0.025
sample_count = 32
"#;

const SAMPLE_DEFERRED_LIGHTING_FEATURE: &str = r#"type = "AcaciaDeferredLightingFeature"
order = 5
"#;

const SAMPLE_SKYBOX_DEFERRED_FEATURE: &str = r#"type = "AcaciaSkyboxFeature"
order = 6
"#;

const SAMPLE_BLOOM_FEATURE: &str = r#"type = "AcaciaBloomFeature"
order = 7
threshold = 1.0
intensity = 0.8
scatter = 0.7
max_iterations = 6
"#;

const SAMPLE_COLOR_GRADING_FEATURE: &str = r#"type = "AcaciaColorGradingFeature"
order = 8
mode = 1
post_exposure = 0.0
contrast = 1.0
saturation = 1.0
temperature = 0.0
tint = 0.0
"#;

const SAMPLE_TONEMAP_DEFERRED_FEATURE: &str = r#"type = "AcaciaTonemapFeature"
order = 9
exposure = 1.0
contrast = 1.0
"#;

const SAMPLE_ANTI_ALIASING_FEATURE: &str = r#"type = "AcaciaAntiAliasingFeature"
order = 10
mode = 1
quality = 2
sharpness = 0.2
"#;

const SAMPLE_COMPOSITE_DEFERRED_FEATURE: &str = r#"type = "AcaciaCompositeFeature"
order = 11
"#;

fn to_pascal_case(s: &str) -> String {
    s.split(['-', '_', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let upper: String = first.to_uppercase().collect();
                    upper + chars.as_str()
                }
            }
        })
        .collect()
}

/// Generate `Directory.Build.props` at project root with absolute paths to engine DLLs.
///
/// MSBuild auto-imports `Directory.Build.props` from ancestor directories, so the
/// user's `.csproj` doesn't need an explicit `<Import>`. This is regenerated every
/// time the editor opens a project, so paths are always fresh.
pub fn generate_directory_build_props(
    project_dir: &Path,
    paths: &EnginePaths,
    package_defines: &str,
) -> Result<(), ProjectError> {
    let engine_path = xml_escape(&paths.engine_dll.to_string_lossy());
    let package_define_property = if package_defines.is_empty() {
        String::new()
    } else {
        format!(
            "\n    <AcaciaEnginePackageDefines>{}</AcaciaEnginePackageDefines>",
            xml_escape(package_defines)
        )
    };
    let script_bin_path = xml_escape(
        &project_dir
            .join(".acacia-cache/scripts/bin")
            .to_string_lossy(),
    );
    let script_obj_path = xml_escape(
        &project_dir
            .join(".acacia-cache/scripts/obj")
            .to_string_lossy(),
    );
    let analyzer_section = match &paths.source_generator_dll {
        Some(p) => format!(
            "\n    <Analyzer Include=\"{}\" />",
            xml_escape(&p.to_string_lossy())
        ),
        None => String::new(),
    };

    let content = format!(
        r#"<!-- Auto-generated by Acacia. Do not check into version control. -->
<Project>
  <PropertyGroup>
    <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
    <!-- Mark the user project as the game's leaf assembly so the Acacia source
         generator emits GeneratedRuntimeBootstrap (the managed FFI surface the
         CoreCLR host resolves to run scripts in play mode). The bootstrap's
         module initializer only registers managed factories, so the field
         scanner / reload build that also consumes this assembly is unaffected. -->
    <AcaciaGameAssembly>true</AcaciaGameAssembly>
    {package_define_property}
  </PropertyGroup>
  <PropertyGroup Condition="'$(AcaciaEnginePackageDefines)' != ''">
    <DefineConstants>$(DefineConstants);$(AcaciaEnginePackageDefines)</DefineConstants>
  </PropertyGroup>
  <!-- Redirect IL build outputs into .acacia-cache so the project tree stays
       clean for normal C# tooling (IDE, `dotnet build`, FieldScanner reload). -->
  <PropertyGroup>
    <BaseOutputPath>{script_bin_path}</BaseOutputPath>
    <BaseIntermediateOutputPath>{script_obj_path}</BaseIntermediateOutputPath>
  </PropertyGroup>
  <ItemGroup>
    <CompilerVisibleProperty Include="AcaciaGameAssembly" />
    <Reference Include="Acacia.Engine">
      <HintPath>{engine_path}</HintPath>
    </Reference>{analyzer_section}
    <Using Include="System.Numerics" />
  </ItemGroup>
</Project>
"#
    );

    std::fs::write(project_dir.join("Directory.Build.props"), content)?;
    Ok(())
}

/// Ensure a project-named `.csproj` exists in `assets/scripts/`. Creates it from
/// the default template if missing. Returns the path to the `.csproj`.
pub fn ensure_csproj(project_dir: &Path, name: &str) -> Result<PathBuf, ProjectError> {
    let scripts_dir = project_dir.join("assets/scripts");
    let pascal_name = to_pascal_case(name);
    let csproj_path = scripts_dir.join(format!("{}.csproj", pascal_name));

    if csproj_path.exists() {
        return Ok(csproj_path);
    }

    std::fs::create_dir_all(&scripts_dir)?;

    let namespace = to_pascal_case(name);
    std::fs::write(
        &csproj_path,
        DEFAULT_CSPROJ.replace("{namespace}", &namespace),
    )?;

    // Create SampleBehaviour.cs if no .cs files exist yet.
    let has_cs = std::fs::read_dir(&scripts_dir)?
        .flatten()
        .any(|e| e.path().extension().is_some_and(|ext| ext == "cs"));

    if !has_cs {
        std::fs::write(
            scripts_dir.join("SampleBehaviour.cs"),
            DEFAULT_SAMPLE_BEHAVIOUR.replace("{namespace}", &namespace),
        )?;
    }

    Ok(csproj_path)
}

/// Generate the project-specific audio bus ID surface from ProjectSettings/audio_mixer.toml.
pub fn generate_project_audio_buses(
    project_dir: &Path,
    namespace: &str,
) -> Result<PathBuf, ProjectError> {
    let config_path = project_dir.join("ProjectSettings/audio_mixer.toml");
    let buses = acacia_bindgen::audio_bus_gen::load_audio_bus_config(&config_path)
        .map_err(|e| ProjectError::Other(e.to_string()))?;
    let csharp = acacia_bindgen::audio_bus_gen::emit_csharp_audio_buses(
        &buses,
        &format!("{namespace}.Scripts"),
        "ProjectAudioBuses",
    )
    .map_err(|e| ProjectError::Other(e.to_string()))?;
    let output_path = project_dir.join("assets/scripts/ProjectAudioBuses.g.cs");
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&output_path, csharp)?;
    Ok(output_path)
}

/// Ensure a `.sln` file exists in the project root. If one already exists it is
/// returned as-is; otherwise a new one is created. Returns the path to the `.sln`.
pub fn ensure_sln(project_dir: &Path, name: &str) -> Result<PathBuf, ProjectError> {
    // Check for any existing .sln file.
    for entry in std::fs::read_dir(project_dir)?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "sln") {
            return Ok(path);
        }
    }

    let pascal_name = to_pascal_case(name);
    let project_guid = format!("{{{}}}", uuid::Uuid::new_v4().to_string().to_uppercase());
    let sln_content = DEFAULT_SLN
        .replace("{project_guid}", &project_guid)
        .replace("{project_name}", &pascal_name);
    let sln_name = format!("{}.sln", pascal_name);
    let sln_path = project_dir.join(&sln_name);
    std::fs::write(&sln_path, sln_content)?;

    Ok(sln_path)
}

/// Ensure `assets/materials/default.acaciadata` exists in the project.
/// Creates it from the default template if missing. Used at editor load time
/// so existing projects get the default material automatically.
pub fn ensure_default_material(project_dir: &Path) -> Result<PathBuf, ProjectError> {
    let mat_dir = project_dir.join("assets/materials");
    let mat_path = mat_dir.join("default.acaciadata");
    if mat_path.exists() {
        return Ok(mat_path);
    }
    std::fs::create_dir_all(&mat_dir)?;
    std::fs::write(&mat_path, DEFAULT_MATERIAL)?;
    Ok(mat_path)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Extract the `type = "..."` header value from a `.acaciadata` file body.
/// Every `.acaciadata` declares its type on its first non-empty line.
fn acaciadata_type(body: &str) -> Option<&str> {
    let first = body.lines().map(str::trim).find(|l| !l.is_empty())?;
    let value = first
        .strip_prefix("type")?
        .trim_start()
        .strip_prefix('=')?
        .trim();
    value.strip_prefix('"')?.strip_suffix('"')
}

/// Build the `assets.registry` TOML for the given `(path, id)` entries.
///
/// `.acaciadata` assets must carry an explicit `type_name`: their extension is
/// ambiguous (unlike `.png`/`.glb`, whose type the build derives from the
/// extension), so the content-group packer rejects `.acaciadata` entries that
/// lack one. The value is read back from each asset's own `type` header so the
/// registry stays in sync with the files — callers must therefore write the
/// `.acaciadata` files before calling this.
///
/// `path` is spelled relative to the assets directory (e.g. `rendering/...`),
/// matching how the import pipeline keys assets; the on-disk read therefore
/// resolves it under `<project_dir>/assets`.
fn asset_registry_toml(
    project_dir: &Path,
    entries: &[(&str, uuid::Uuid)],
) -> std::io::Result<String> {
    let mut content = String::new();
    for (path, id) in entries {
        content.push_str("[[assets]]\n");
        content.push_str("id = \"");
        content.push_str(&id.to_string());
        content.push_str("\"\n");
        content.push_str("path = \"");
        content.push_str(path);
        content.push_str("\"\n");
        if path.ends_with(".acaciadata") {
            let body = std::fs::read_to_string(project_dir.join("assets").join(path))?;
            if let Some(type_name) = acaciadata_type(&body) {
                content.push_str("type_name = \"");
                content.push_str(type_name);
                content.push_str("\"\n");
            }
        }
        content.push('\n');
    }
    Ok(content)
}

fn startup_world_for_packages(engine_packages: &[String]) -> StartupWorld {
    let has_render2d = engine_packages
        .iter()
        .any(|package| package == "acacia-render2d");
    let has_render3d = engine_packages
        .iter()
        .any(|package| package == "acacia-render3d");
    if has_render2d && !has_render3d {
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

[audio]
backend = "builtin"

[scripting]
runtime = "coreclr"
entry_assembly = "GameAssembly"

[editor]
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
        template,
        skip_git_init,
        engine_paths,
    } = options;
    let (packages, startup_world) = match template {
        Template::Default => (
            DEFAULT_3D_PACKAGES
                .iter()
                .map(|package| (*package).to_string())
                .collect::<Vec<_>>(),
            StartupWorld::Empty3D,
        ),
        Template::Game2D => (
            GAME_2D_PACKAGES
                .iter()
                .map(|package| (*package).to_string())
                .collect::<Vec<_>>(),
            StartupWorld::Camera2D,
        ),
    };
    create_project_package_driven(
        project_dir,
        name,
        force,
        &packages,
        startup_world,
        skip_git_init,
        engine_paths,
    )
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
    let renderer_id = uuid::Uuid::new_v4();
    let forward_plus_renderer_id = uuid::Uuid::new_v4();
    let deferred_renderer_id = uuid::Uuid::new_v4();
    let shadow_feature_id = uuid::Uuid::new_v4();
    let opaque_feature_id = uuid::Uuid::new_v4();
    let forward_plus_feature_id = uuid::Uuid::new_v4();
    let skybox_feature_id = uuid::Uuid::new_v4();
    let tonemap_feature_id = uuid::Uuid::new_v4();
    let ui_overlay_feature_id = uuid::Uuid::new_v4();
    let composite_feature_id = uuid::Uuid::new_v4();
    let gbuffer_feature_id = uuid::Uuid::new_v4();
    let depth_copy_feature_id = uuid::Uuid::new_v4();
    let decal_feature_id = uuid::Uuid::new_v4();
    let ssao_feature_id = uuid::Uuid::new_v4();
    let deferred_lighting_feature_id = uuid::Uuid::new_v4();
    let deferred_skybox_feature_id = uuid::Uuid::new_v4();
    let bloom_feature_id = uuid::Uuid::new_v4();
    let color_grading_feature_id = uuid::Uuid::new_v4();
    let deferred_tonemap_feature_id = uuid::Uuid::new_v4();
    let anti_aliasing_feature_id = uuid::Uuid::new_v4();
    let deferred_composite_feature_id = uuid::Uuid::new_v4();

    std::fs::create_dir_all(project_dir.join("assets/worlds"))?;
    std::fs::create_dir_all(project_dir.join("assets/materials"))?;
    std::fs::create_dir_all(project_dir.join("assets/rendering/features"))?;
    std::fs::create_dir_all(project_dir.join("assets/rendering/samples"))?;
    std::fs::create_dir_all(project_dir.join(".acacia/hooks"))?;
    std::fs::create_dir_all(project_dir.join(".acacia-cache"))?;
    std::fs::create_dir_all(project_dir.join("ProjectSettings"))?;
    std::fs::create_dir_all(project_dir.join("assets/scripts"))?;

    std::fs::write(
        project_dir.join("acacia.toml"),
        manifest_for_packages(name, engine_packages),
    )?;
    let render_assets = [
        ("rendering/default_renderer.acaciadata", renderer_id),
        (
            "rendering/samples/forward_plus_renderer.acaciadata",
            forward_plus_renderer_id,
        ),
        (
            "rendering/samples/deferred_renderer.acaciadata",
            deferred_renderer_id,
        ),
        (
            "rendering/features/shadow_csm.acaciadata",
            shadow_feature_id,
        ),
        ("rendering/features/opaque.acaciadata", opaque_feature_id),
        (
            "rendering/features/forward_plus_lighting.acaciadata",
            forward_plus_feature_id,
        ),
        ("rendering/features/skybox.acaciadata", skybox_feature_id),
        ("rendering/features/tonemap.acaciadata", tonemap_feature_id),
        (
            "rendering/features/ui_overlay.acaciadata",
            ui_overlay_feature_id,
        ),
        (
            "rendering/features/composite.acaciadata",
            composite_feature_id,
        ),
        (
            "rendering/features/deferred_gbuffer.acaciadata",
            gbuffer_feature_id,
        ),
        (
            "rendering/features/deferred_depth_copy.acaciadata",
            depth_copy_feature_id,
        ),
        (
            "rendering/features/deferred_decals.acaciadata",
            decal_feature_id,
        ),
        (
            "rendering/features/deferred_ssao.acaciadata",
            ssao_feature_id,
        ),
        (
            "rendering/features/deferred_lighting.acaciadata",
            deferred_lighting_feature_id,
        ),
        (
            "rendering/features/deferred_skybox.acaciadata",
            deferred_skybox_feature_id,
        ),
        (
            "rendering/features/deferred_bloom.acaciadata",
            bloom_feature_id,
        ),
        (
            "rendering/features/deferred_color_grading.acaciadata",
            color_grading_feature_id,
        ),
        (
            "rendering/features/deferred_tonemap.acaciadata",
            deferred_tonemap_feature_id,
        ),
        (
            "rendering/features/deferred_anti_aliasing.acaciadata",
            anti_aliasing_feature_id,
        ),
        (
            "rendering/features/deferred_composite.acaciadata",
            deferred_composite_feature_id,
        ),
    ];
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
        StartupWorld::Empty3D => DEFAULT_NODE_TREE
            .replace("{tree_id}", &tree_id.to_string())
            .replace("{root_id}", &root_id.to_string()),
        StartupWorld::Camera2D => DEFAULT_NODE_TREE_2D
            .replace("{tree_id}", &tree_id.to_string())
            .replace("{root_id}", &root_id.to_string())
            .replace("{camera_id}", &camera_id.to_string()),
    };
    std::fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        world_contents,
    )?;

    std::fs::write(
        project_dir.join("assets/materials/default.acaciadata"),
        DEFAULT_MATERIAL,
    )?;
    // Authored additively onto the plugin-assembled deferred baseline, so this lists
    // only dependency-safe passes: shadow (replaces the baseline's in place) and the
    // UI overlay (added on top). The deferred 3D + post-process passes come from the
    // baseline; the samples/ renderers show the full chains for full-replace authoring.
    let feature_assets = [shadow_feature_id, ui_overlay_feature_id]
        .iter()
        .map(|id| format!("\"{id}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project_dir.join("assets/rendering/default_renderer.acaciadata"),
        DEFAULT_RENDERER.replace("{feature_assets}", &feature_assets),
    )?;
    let forward_plus_feature_assets = [
        shadow_feature_id,
        forward_plus_feature_id,
        opaque_feature_id,
        skybox_feature_id,
        tonemap_feature_id,
        composite_feature_id,
    ]
    .iter()
    .map(|id| format!("\"{id}\""))
    .collect::<Vec<_>>()
    .join(", ");
    std::fs::write(
        project_dir.join("assets/rendering/samples/forward_plus_renderer.acaciadata"),
        SAMPLE_FORWARD_PLUS_RENDERER.replace("{feature_assets}", &forward_plus_feature_assets),
    )?;
    let deferred_feature_assets = [
        shadow_feature_id,
        gbuffer_feature_id,
        depth_copy_feature_id,
        decal_feature_id,
        ssao_feature_id,
        deferred_lighting_feature_id,
        deferred_skybox_feature_id,
        bloom_feature_id,
        color_grading_feature_id,
        deferred_tonemap_feature_id,
        anti_aliasing_feature_id,
        deferred_composite_feature_id,
    ]
    .iter()
    .map(|id| format!("\"{id}\""))
    .collect::<Vec<_>>()
    .join(", ");
    std::fs::write(
        project_dir.join("assets/rendering/samples/deferred_renderer.acaciadata"),
        SAMPLE_DEFERRED_RENDERER.replace("{feature_assets}", &deferred_feature_assets),
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/shadow_csm.acaciadata"),
        DEFAULT_SHADOW_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/opaque.acaciadata"),
        DEFAULT_OPAQUE_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/forward_plus_lighting.acaciadata"),
        SAMPLE_FORWARD_PLUS_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/skybox.acaciadata"),
        DEFAULT_SKYBOX_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/tonemap.acaciadata"),
        DEFAULT_TONEMAP_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/ui_overlay.acaciadata"),
        DEFAULT_UI_OVERLAY_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/composite.acaciadata"),
        DEFAULT_COMPOSITE_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/deferred_gbuffer.acaciadata"),
        SAMPLE_GBUFFER_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/deferred_depth_copy.acaciadata"),
        SAMPLE_DEPTH_COPY_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/deferred_decals.acaciadata"),
        SAMPLE_DECAL_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/deferred_ssao.acaciadata"),
        SAMPLE_SSAO_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/deferred_lighting.acaciadata"),
        SAMPLE_DEFERRED_LIGHTING_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/deferred_skybox.acaciadata"),
        SAMPLE_SKYBOX_DEFERRED_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/deferred_bloom.acaciadata"),
        SAMPLE_BLOOM_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/deferred_color_grading.acaciadata"),
        SAMPLE_COLOR_GRADING_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/deferred_tonemap.acaciadata"),
        SAMPLE_TONEMAP_DEFERRED_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/deferred_anti_aliasing.acaciadata"),
        SAMPLE_ANTI_ALIASING_FEATURE,
    )?;
    std::fs::write(
        project_dir.join("assets/rendering/features/deferred_composite.acaciadata"),
        SAMPLE_COMPOSITE_DEFERRED_FEATURE,
    )?;

    // Write the registry only after the .acaciadata files exist: the build's
    // content-group packer requires every .acaciadata entry to carry an
    // explicit type_name (the extension alone is ambiguous), which we read back
    // from each asset's own `type` header.
    std::fs::write(
        project_dir.join("assets.registry"),
        asset_registry_toml(project_dir, &render_assets)?,
    )?;

    let namespace = to_pascal_case(name);
    let scaffold_csharp = !matches!(startup_world, StartupWorld::Camera2D);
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

        match engine_paths {
            Some(paths) => generate_directory_build_props(project_dir, paths, &package_defines)?,
            None => {
                tracing::warn!(
                    "Engine DLLs not found — Directory.Build.props not generated. \
                     The C# project will not build until engine DLLs are available. \
                     Re-open the project in the editor to auto-generate it."
                );
            }
        }
    }

    std::fs::write(
        project_dir.join("ProjectSettings/physics.acaciadata"),
        DEFAULT_PHYSICS,
    )?;
    std::fs::write(
        project_dir.join("ProjectSettings/physics2d.acaciadata"),
        DEFAULT_PHYSICS2D,
    )?;
    std::fs::write(
        project_dir.join("ProjectSettings/layers.acaciadata"),
        DEFAULT_LAYERS,
    )?;
    std::fs::write(
        project_dir.join("ProjectSettings/input.acaciadata"),
        DEFAULT_INPUT,
    )?;
    std::fs::write(
        project_dir.join("ProjectSettings/audio_mixer.acaciadata"),
        DEFAULT_AUDIO_MIXER,
    )?;
    // `audio_mixer.toml` drives the C# audio-bus generator. Only emit it when
    // C# scaffolding is enabled so render-only starter projects do not need dotnet.
    if scaffold_csharp {
        std::fs::write(
            project_dir.join("ProjectSettings/audio_mixer.toml"),
            DEFAULT_AUDIO_MIXER_GRAPH,
        )?;
    }
    std::fs::write(
        project_dir.join("ProjectSettings/terrain.acaciadata"),
        DEFAULT_TERRAIN,
    )?;
    std::fs::write(
        project_dir.join("ProjectSettings/player.acaciadata"),
        DEFAULT_PLAYER,
    )?;
    std::fs::write(
        project_dir.join("ProjectSettings/tags.acaciadata"),
        DEFAULT_TAGS,
    )?;
    std::fs::write(
        project_dir.join("ProjectSettings/render_pipeline.acaciadata"),
        DEFAULT_RENDER_PIPELINE.replace("{renderer_id}", &renderer_id.to_string()),
    )?;
    if scaffold_csharp {
        generate_project_audio_buses(project_dir, &namespace)?;
    }

    if !skip_git_init {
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
            .join("ProjectSettings/physics.acaciadata")
            .exists());
        assert!(project_path
            .join("ProjectSettings/layers.acaciadata")
            .exists());
        assert!(project_path
            .join("ProjectSettings/input.acaciadata")
            .exists());
        assert!(project_path
            .join("ProjectSettings/audio_mixer.acaciadata")
            .exists());
        assert!(project_path
            .join("ProjectSettings/audio_mixer.toml")
            .exists());
        assert!(project_path
            .join("ProjectSettings/terrain.acaciadata")
            .exists());
        assert!(project_path
            .join("ProjectSettings/player.acaciadata")
            .exists());
        assert!(project_path
            .join("ProjectSettings/tags.acaciadata")
            .exists());
        assert!(project_path
            .join("ProjectSettings/render_pipeline.acaciadata")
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
            project_path.join("ProjectSettings/render_pipeline.acaciadata"),
        )
        .unwrap();
        let pipeline: toml::Table = toml::from_str(&pipeline).unwrap();
        let renderer_id = pipeline["default_renderer"].as_str().unwrap();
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
            std::fs::read_to_string(project_path.join("ProjectSettings/physics.acaciadata"))
                .unwrap();
        assert!(physics.starts_with("type = \"Physics3DSettings\""));

        let layers =
            std::fs::read_to_string(project_path.join("ProjectSettings/layers.acaciadata"))
                .unwrap();
        assert!(layers.starts_with("type = \"LayerSettings\""));

        let render_pipeline = std::fs::read_to_string(
            project_path.join("ProjectSettings/render_pipeline.acaciadata"),
        )
        .unwrap();
        assert!(render_pipeline.starts_with("type = \"AcaciaRenderPipelineAsset\""));
        assert!(render_pipeline.contains("default_renderer = \""));

        let renderer = std::fs::read_to_string(
            project_path.join("assets/rendering/default_renderer.acaciadata"),
        )
        .unwrap();
        assert!(renderer.starts_with("type = \"AcaciaRendererAsset\""));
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
        std::fs::write(&engine_dll, b"fake-dll").unwrap();
        std::fs::write(&generator_dll, b"fake-analyzer").unwrap();

        let paths = EnginePaths {
            engine_dll: engine_dll.clone(),
            source_generator_dll: Some(generator_dll.clone()),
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
                template: Template::Game2D,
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
                template: Template::Game2D,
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
    fn template_2d_skips_csharp_scaffolding() {
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().join("template-2d-no-cs");

        create_project(
            &project_path,
            "template-2d-no-cs",
            ScaffoldOptions {
                template: Template::Game2D,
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
                .join("ProjectSettings/audio_mixer.toml")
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
                template: Template::Game2D,
                skip_git_init: true,
                ..Default::default()
            },
        )
        .unwrap();

        let manifest = crate::manifest::ProjectManifest::load(&project_path).unwrap();
        let packages = manifest.resolve_engine_packages().unwrap();
        assert!(packages.contains("acacia-core"));
        assert!(packages.contains("acacia-editor"));
        assert!(packages.contains("acacia-render"));
        assert!(packages.contains("acacia-render2d"));
        assert!(packages.contains("acacia-navigation2d"));
        assert!(!packages.contains("acacia-render3d"));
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
