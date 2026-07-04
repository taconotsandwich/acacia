pub(super) const DEFAULT_GITATTRIBUTES: &str = "*.acacia merge=acacia\n";

pub(super) const DEFAULT_GITCONFIG: &str = r#"[merge "acacia"]
    name = Acacia node merge driver
    driver = acacia merge-tool %O %A %B %P
    recursive = binary

[core]
    hooksPath = .acacia/hooks
"#;

pub(super) const DEFAULT_GITIGNORE: &str =
    ".acacia-cache/\n.acacia-packages/\nbuild/\nDirectory.Build.props\nacacia.local.toml\n";

pub(super) const DEFAULT_CSPROJ: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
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

pub(super) const DEFAULT_SAMPLE_BEHAVIOUR: &str = r#"using Acacia.Engine;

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

pub(super) const DEFAULT_PRE_COMMIT: &str = r#"#!/bin/sh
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

/// 3D-flavored startup world. A `Root` node plus a `Camera` and a
/// `DirectionalLight` child, mirroring `DEFAULT_NODE_TREE_2D`'s camera +
/// background seeding so a freshly scaffolded 3D project shows it's rendering
/// (rather than a black Game View) before any mesh is added (finding N1). The
/// camera sits behind the origin on -Z with an identity rotation: local +Z is
/// the node's forward direction (see camera.rs's `view_matrix`), so it already
/// looks back toward the origin without any rotation math. `ClearColor*`
/// matches the 2D template's dark blue-gray for visual parity between the two
/// startup worlds.
pub(super) const DEFAULT_NODE_TREE: &str = r#"[node_file]
id = "{tree_id}"
name = "main"
format_version = 1

[[node]]
id = "{root_id}"
name = "Root"
dimension = "3d"

[[node]]
id = "{camera_id}"
name = "Camera"
parent = "{root_id}"
dimension = "3d"

[node.transform_3d]
position = [0.0, 1.0, -6.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.Camera3D]
ClearMode = "SolidColor"
ClearColorR = 0.08
ClearColorG = 0.10
ClearColorB = 0.14
ClearColorA = 1.0

[[node]]
id = "{light_id}"
name = "Directional Light"
parent = "{root_id}"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.DirectionalLight3D]
color = [1.0, 1.0, 1.0]
intensity = 1.0
enabled = true
"#;

/// 2D-flavored startup world. One `Root` node and one `Camera` node, both
/// carrying `LocalTransform2D` and explicit `dimension = "2d"` so the loader
/// treats the whole tree as 2D. Background color is a dark blue-gray so a
/// freshly scaffolded project shows it's rendering even before any sprite is
/// added.
pub(super) const DEFAULT_NODE_TREE_2D: &str = r#"[node_file]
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

pub(super) const DEFAULT_SLN: &str = "\u{feff}\r\nMicrosoft Visual Studio Solution File, Format Version 12.00\r\n# Visual Studio Version 17\r\nVisualStudioVersion = 17.0.31903.59\r\nMinimumVisualStudioVersion = 10.0.40219.1\r\nProject(\"{FAE04EC0-301F-11D3-BF4B-00C04F79EFBC}\") = \"{project_name}\", \"assets\\scripts\\{project_name}.csproj\", \"{project_guid}\"\r\nEndProject\r\nGlobal\r\n\tGlobalSection(SolutionConfigurationPlatforms) = preSolution\r\n\t\tDebug|Any CPU = Debug|Any CPU\r\n\t\tRelease|Any CPU = Release|Any CPU\r\n\tEndGlobalSection\r\n\tGlobalSection(ProjectConfigurationPlatforms) = postSolution\r\n\t\t{project_guid}.Debug|Any CPU.ActiveCfg = Debug|Any CPU\r\n\t\t{project_guid}.Debug|Any CPU.Build.0 = Debug|Any CPU\r\n\t\t{project_guid}.Release|Any CPU.ActiveCfg = Release|Any CPU\r\n\t\t{project_guid}.Release|Any CPU.Build.0 = Release|Any CPU\r\n\tEndGlobalSection\r\nEndGlobal\r\n";

pub(super) const DEFAULT_MATERIAL: &str = r#"type = "acacia.material.unlit"

base_color = [1.0, 1.0, 1.0, 1.0]
alpha_mode = "opaque"
"#;

pub(super) const DEFAULT_PHYSICS: &str = r#"type = "Physics3DSettings"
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

pub(super) const DEFAULT_PHYSICS2D: &str = r#"type = "Physics2DSettings"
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

pub(super) const DEFAULT_LAYERS: &str = r#"type = "LayerSettings"
layer_names = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,"
collision_matrix_3d = [4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295]
collision_matrix_2d = [4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295, 4294967295]
"#;

pub(super) const DEFAULT_INPUT: &str = r#"type = "InputSettings"
default_scheme = "KeyboardMouse"
log_capacity = 120
"#;

pub(super) const DEFAULT_AUDIO_MIXER: &str = r#"type = "AudioMixerSettings"
sample_rate = 48000
buffer_size = 512
physical_voices = 64
virtual_voices = 512
speed_of_sound = 343.0
"#;

pub(super) const DEFAULT_AUDIO_MIXER_GRAPH: &str = r#"[[buses]]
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

pub(super) const DEFAULT_TERRAIN: &str = r#"type = "TerrainSettings"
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

pub(super) const DEFAULT_PLAYER: &str = r#"type = "PlayerSettings"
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

pub(super) const DEFAULT_TAGS: &str = r#"type = "TagSettings"
tags = ["Untagged", "Player", "Enemy", "MainCamera", "GameController", "Respawn", "Finish", "EditorOnly"]
"#;

pub(super) const DEFAULT_RENDER_PIPELINE: &str = r#"type = "AcaciaRenderPipelineAsset"
default_renderer = "{renderer_id}"
"#;

pub(super) const DEFAULT_RENDERER: &str = r#"type = "AcaciaRendererAsset"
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

pub(super) const SAMPLE_FORWARD_PLUS_RENDERER: &str = r#"type = "AcaciaRendererAsset"
rendering_path = 1
render_scale = 1.0
hdr_format = 0
ldr_format = 0
depth_format = 0
sample_count = 1
feature_assets = [{feature_assets}]
"#;

pub(super) const SAMPLE_DEFERRED_RENDERER: &str = r#"type = "AcaciaRendererAsset"
rendering_path = 2
render_scale = 1.0
hdr_format = 0
ldr_format = 0
depth_format = 0
sample_count = 1
feature_assets = [{feature_assets}]
"#;

pub(super) const DEFAULT_SHADOW_FEATURE: &str = r#"type = "AcaciaShadowFeature"
order = 0
atlas_size = 2048
cascade_count = 4
max_distance = 100.0
depth_bias = 0.005
slope_bias = 1.5
cascade_split_lambda = 0.5
quality = 1
"#;

pub(super) const DEFAULT_OPAQUE_FEATURE: &str = r#"type = "AcaciaOpaqueFeature"
order = 1
"#;

pub(super) const SAMPLE_FORWARD_PLUS_FEATURE: &str = r#"type = "AcaciaForwardPlusLightingFeature"
order = 1
tile_size = 16
cluster_count_z = 24
max_lights_per_cluster = 64
"#;

pub(super) const DEFAULT_SKYBOX_FEATURE: &str = r#"type = "AcaciaSkyboxFeature"
order = 2
"#;

pub(super) const DEFAULT_TONEMAP_FEATURE: &str = r#"type = "AcaciaTonemapFeature"
order = 3
exposure = 1.0
contrast = 1.0
"#;

pub(super) const DEFAULT_UI_OVERLAY_FEATURE: &str = r#"type = "AcaciaUiOverlayFeature"
order = 4
"#;

pub(super) const DEFAULT_COMPOSITE_FEATURE: &str = r#"type = "AcaciaCompositeFeature"
order = 5
"#;

pub(super) const SAMPLE_GBUFFER_FEATURE: &str = r#"type = "AcaciaGBufferFeature"
order = 1
"#;

pub(super) const SAMPLE_DEPTH_COPY_FEATURE: &str = r#"type = "AcaciaDepthCopyFeature"
order = 2
"#;

pub(super) const SAMPLE_DECAL_FEATURE: &str = r#"type = "AcaciaDecalFeature"
enabled = false
order = 3
"#;

pub(super) const SAMPLE_SSAO_FEATURE: &str = r#"type = "AcaciaSsaoFeature"
order = 4
radius = 0.5
bias = 0.025
sample_count = 32
"#;

pub(super) const SAMPLE_DEFERRED_LIGHTING_FEATURE: &str = r#"type = "AcaciaDeferredLightingFeature"
order = 5
"#;

pub(super) const SAMPLE_SKYBOX_DEFERRED_FEATURE: &str = r#"type = "AcaciaSkyboxFeature"
order = 6
"#;

pub(super) const SAMPLE_BLOOM_FEATURE: &str = r#"type = "AcaciaBloomFeature"
order = 7
threshold = 1.0
intensity = 0.8
scatter = 0.7
max_iterations = 6
"#;

pub(super) const SAMPLE_COLOR_GRADING_FEATURE: &str = r#"type = "AcaciaColorGradingFeature"
order = 8
mode = 1
post_exposure = 0.0
contrast = 1.0
saturation = 1.0
temperature = 0.0
tint = 0.0
"#;

pub(super) const SAMPLE_TONEMAP_DEFERRED_FEATURE: &str = r#"type = "AcaciaTonemapFeature"
order = 9
exposure = 1.0
contrast = 1.0
"#;

pub(super) const SAMPLE_ANTI_ALIASING_FEATURE: &str = r#"type = "AcaciaAntiAliasingFeature"
order = 10
mode = 1
quality = 2
sharpness = 0.2
"#;

pub(super) const SAMPLE_COMPOSITE_DEFERRED_FEATURE: &str = r#"type = "AcaciaCompositeFeature"
order = 11
"#;

pub(super) fn to_pascal_case(s: &str) -> String {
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
