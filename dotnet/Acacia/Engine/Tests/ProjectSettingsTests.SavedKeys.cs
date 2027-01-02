using System.Reflection;
using Acacia.Editor;
using Acacia.Engine.Audio;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Engine.Lighting3D;
using Acacia.Engine.Physics;
using Acacia.Engine.Physics2D;
using Acacia.Engine.Physics3D;
using Acacia.Engine.Post;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Window;
using Acacia.Shared;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The keys the settings and data classes save under: the snake_case form of each PascalCase
/// field name, which is how the native readers, the project templates and the saved files spell them.
/// </summary>
public partial class ProjectSettingsTests
{
    public static TheoryData<Type, string[]> SettingsSavedKeys =>
        new()
        {
            { typeof(AudioBusConfig), new[] { "effects", "id", "name", "parent", "sidechain", "vca", "volume_db" } },
            { typeof(AudioMasterConfig), new[] { "effects", "volume_db" } },
            {
                typeof(AudioMixerSettingsAsset),
                new[]
                {
                    "buffer_size",
                    "buses",
                    "command_queue_capacity",
                    "master",
                    "max_stream_voices",
                    "mix_layout",
                    "output_backend",
                    "output_device",
                    "output_fallback_backend",
                    "output_mode",
                    "physical_voices",
                    "retired_buses",
                    "sample_rate",
                    "sends",
                    "spatializer",
                    "speed_of_sound",
                    "stream_decode_frames",
                    "stream_prebuffer_percent",
                    "stream_read_chunk_bytes",
                    "stream_refill_percent",
                    "stream_ring_ms",
                    "vcas",
                    "virtual_voices",
                }
            },
            {
                typeof(AudioSidechainConfig),
                new[] { "attack_seconds", "key_bus", "ratio", "release_seconds", "threshold_db" }
            },
            { typeof(AudioVcaConfig), new[] { "name", "volume_db" } },
            { typeof(CollisionSettingsAsset), new[] { "layer_names", "presets" } },
            { typeof(InputSettingsAsset), new[] { "log_capacity" } },
            {
                typeof(LightingBakeProfileAsset),
                new[]
                {
                    "bounces",
                    "denoise_lightmaps",
                    "lightmap_max_size",
                    "lightmap_texels_per_unit",
                    "samples",
                    "seed",
                }
            },
            {
                typeof(PhysicsSettings2DAsset),
                new[] { "fixed_timestep", "gravity", "position_iterations", "simulation_mode", "velocity_iterations" }
            },
            {
                typeof(PhysicsSettings3DAsset),
                new[]
                {
                    "angular_sleep_threshold",
                    "ccd_enabled",
                    "fixed_timestep",
                    "gravity",
                    "linear_sleep_threshold",
                    "max_velocity",
                    "position_iterations",
                    "queries_hit_triggers",
                    "sleep_time_threshold",
                    "velocity_iterations",
                }
            },
            {
                typeof(PlayerSettingsAsset),
                new[]
                {
                    "color_space",
                    "default_cursor_lock_mode",
                    "default_cursor_visible",
                    "default_height",
                    "default_reduced_motion",
                    "default_text_scale",
                    "default_width",
                    "follow_system_reduced_motion",
                    "follow_system_text_scale",
                    "frame_render_mode",
                    "frame_update_mode",
                    "fullscreen_mode",
                    "present_mode",
                    "resizable",
                    "run_in_background",
                    "target_frame_rate",
                }
            },
            { typeof(RenderLayerSettingsAsset), new[] { "layer_names" } },
            { typeof(AudioSendConfig), new[] { "level", "source", "tap", "target" } },
            { typeof(AudioRetiredBusConfig), new[] { "id", "name", "replacement" } },
            { typeof(CollisionFilter), new[] { "mask", "membership" } },
        };

    [Theory]
    [MemberData(nameof(SettingsSavedKeys))]
    public void SettingsClasses_SaveEveryFieldUnderItsSnakeCaseKey(Type type, string[] keys)
    {
        object instance = Activator.CreateInstance(type, nonPublic: true)!;
        FieldInfo[] fields = type.GetFields(BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic)
            .Where(field => field.IsPublic || field.IsDefined(typeof(SerializeFieldAttribute)))
            .ToArray();
        MethodInfo write = typeof(TreeSerializer).GetMethod(nameof(TreeSerializer.WriteTable))!.MakeGenericMethod(type);

        var table = (Dictionary<string, object>)write.Invoke(null, [instance])!;

        Assert.Equal(keys, fields.Select(field => AcaciaNaming.StoredKey(field.Name)).Order(StringComparer.Ordinal));
        Assert.All(table.Keys, key => Assert.Contains(key, keys));
    }

    public static TheoryData<Type, string[]> RenderingSavedKeys =>
        new()
        {
            {
                typeof(AcaciaAntiAliasingFeatureAsset),
                new[] { "enabled", "event", "mode", "order", "quality", "sharpness" }
            },
            {
                typeof(AcaciaBloomFeatureAsset),
                new[] { "enabled", "event", "intensity", "max_iterations", "order", "scatter", "threshold" }
            },
            {
                typeof(AcaciaColorGradingFeatureAsset),
                new[]
                {
                    "contrast",
                    "enabled",
                    "event",
                    "lut",
                    "mode",
                    "order",
                    "post_exposure",
                    "saturation",
                    "temperature",
                    "tint",
                }
            },
            {
                typeof(AcaciaRenderPipelineAsset),
                new[]
                {
                    "color_vision_deficiency",
                    "color_vision_mode",
                    "color_vision_strength",
                    "default_camera2d_renderer",
                    "default_camera3d_exposure_mode",
                    "default_camera3d_renderer",
                    "depth_format",
                    "hdr_format",
                    "ldr_format",
                    "quality_levels",
                    "render_scale",
                    "sample_count",
                }
            },
            {
                typeof(AcaciaRenderQualityLevel),
                new[]
                {
                    "default_camera2d_renderer",
                    "default_camera3d_renderer",
                    "hdr_format",
                    "minimum_features",
                    "render_scale",
                    "renderer_substitutions",
                    "sample_count",
                }
            },
            { typeof(AcaciaTonemapFeatureAsset), new[] { "contrast", "enabled", "event", "order" } },
            {
                typeof(AcaciaRenderer2DAsset),
                new[]
                {
                    "drawn_pass_tags",
                    "feature_assets",
                    "isometric_angle",
                    "pixel_snap_mode",
                    "pixels_per_unit",
                    "upscale_filter",
                }
            },
            {
                typeof(AcaciaContactShadowFeatureAsset),
                new[] { "enabled", "event", "half_resolution", "length", "max_distance", "order", "steps", "thickness" }
            },
            { typeof(AcaciaDepthOfFieldFeatureAsset), new[] { "enabled", "event", "max_blur_radius", "order" } },
            {
                typeof(AcaciaGpuCullFeatureAsset),
                new[] { "enabled", "event", "max_instances", "occlusion_culling", "order" }
            },
            { typeof(AcaciaHiZBuildFeatureAsset), new[] { "enabled", "event", "max_mip_levels", "order" } },
            {
                typeof(AcaciaIndirectDrawFeatureAsset),
                new[] { "compact_draws", "enabled", "event", "max_draws", "order" }
            },
            {
                typeof(AcaciaLightClustersFeatureAsset),
                new[] { "cluster_count_z", "enabled", "event", "max_lights_per_cluster", "order", "tile_size" }
            },
            {
                typeof(AcaciaMotionBlurFeatureAsset),
                new[] { "amount", "enabled", "event", "max_blur_radius", "order", "sample_count" }
            },
            { typeof(AcaciaRenderer3DAsset), new[] { "drawn_pass_tags", "feature_assets", "rendering_path" } },
            {
                typeof(AcaciaShadowFeatureAsset),
                new[]
                {
                    "atlas_size",
                    "cascade_count",
                    "cascade_split_lambda",
                    "depth_bias",
                    "enabled",
                    "event",
                    "filter",
                    "max_distance",
                    "normal_bias",
                    "order",
                    "quality",
                    "slope_bias",
                }
            },
            {
                typeof(AcaciaSkinnedMeshDeformFeatureAsset),
                new[] { "enabled", "event", "gpu_skinning", "max_bones_per_mesh", "order" }
            },
            {
                typeof(AcaciaSkyFeatureAsset),
                new[] { "aerial_slices", "clouds_quality", "enabled", "environment_update", "event", "order" }
            },
            { typeof(AcaciaSsaoFeatureAsset), new[] { "bias", "enabled", "event", "order", "radius", "sample_count" } },
            {
                typeof(AcaciaSsrFeatureAsset),
                new[] { "enabled", "event", "max_distance", "max_steps", "order", "thickness" }
            },
            {
                typeof(AcaciaTemporalAntiAliasingFeatureAsset),
                new[] { "anti_flicker", "current_frame_weight", "enabled", "event", "order", "quality", "sharpness" }
            },
            {
                typeof(AcaciaVolumetricFeatureAsset),
                new[] { "depth_slices", "enabled", "event", "grid_height", "grid_width", "order" }
            },
        };

    [Theory]
    [MemberData(nameof(RenderingSavedKeys))]
    public void RenderingAssets_SaveEveryPrivateFieldUnderItsSnakeCaseKey(Type type, string[] keys)
    {
        object instance = Activator.CreateInstance(type, nonPublic: true)!;
        const BindingFlags Declared =
            BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
        var fields = new List<FieldInfo>();
        for (Type? owner = type; owner != null && owner != typeof(AcaciaDataAsset); owner = owner.BaseType)
            fields.AddRange(owner.GetFields(Declared).Where(field => field.IsDefined(typeof(SerializeFieldAttribute))));
        MethodInfo write = typeof(TreeSerializer).GetMethod(nameof(TreeSerializer.WriteTable))!.MakeGenericMethod(type);

        var table = (Dictionary<string, object>)write.Invoke(null, [instance])!;

        Assert.All(fields, field => Assert.True(field.IsPrivate, field.Name));
        Assert.Equal(keys, fields.Select(field => AcaciaNaming.StoredKey(field.Name)).Order(StringComparer.Ordinal));
        Assert.All(table.Keys, key => Assert.Contains(key, keys));
    }

    [Theory]
    [InlineData("_sampleCount", "sample_count")]
    [InlineData("sampleCount", "sample_count")]
    [InlineData("SampleCount", "sample_count")]
    [InlineData("_graph", "graph")]
    [InlineData("__graph", "_graph")]
    [InlineData("_", "_")]
    [InlineData("_defaultCamera3dRenderer", "default_camera3d_renderer")]
    public void StoredKey_DropsOneLeadingUnderscoreAndSnakeCases(string name, string key)
    {
        Assert.Equal(key, AcaciaNaming.StoredKey(name));
    }

    [Fact]
    public void PlayerSettingsAsset_LoadsTheCheckedInProjectSettingsKeys()
    {
        DataBridge.ClearCache();
        string path = SerializationFixtures.RepositoryPath(
            "crates/acacia-editor-app/settings/player/player.acaciadata"
        );

        LoadDataAsset("settings://player", File.ReadAllText(path));

        PlayerSettingsAsset player = ProjectSettings.Get<PlayerSettingsAsset>();
        Assert.Equal(
            (1100, 720, WindowMode.Windowed, true),
            (player.DefaultWidth, player.DefaultHeight, player.FullscreenMode, player.Resizable)
        );
        Assert.Equal(
            (FrameUpdateMode.OnDemand, FrameRenderMode.OnDemand, ColorSpace.Gamma),
            (player.FrameUpdateMode, player.FrameRenderMode, player.ColorSpace)
        );
        Assert.Equal((true, CursorLockMode.None), (player.DefaultCursorVisible, player.DefaultCursorLockMode));
    }
}
