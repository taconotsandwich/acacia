using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Serialization;
using Acacia.Engine.Terrain3D;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void Get_ReturnsDefaults_WhenNotLoaded()
    {
        DataBridge.ClearCache();
        var physics = ProjectSettings.Get<PhysicsSettings3D>();
        Assert.Equal(AssetId.FromStableName("settings://physics"), physics.Id);
        Assert.Equal(0.016666f, physics.fixed_timestep, 5);
        Assert.Equal(4, physics.velocity_iterations);
    }

    [Fact]
    public void Get_ThrowsForNonSettingsType()
    {
        Assert.Throws<InvalidOperationException>(() =>
            ProjectSettings.Get<TestDataAsset>());
    }

    [Fact]
    public void Get_ReturnsCachedInstance()
    {
        DataBridge.ClearCache();

        // First call returns a new default
        var first = ProjectSettings.Get<InputSettings>();
        Assert.Equal("KeyboardMouse", first.default_scheme);

        LoadDataAsset("settings://input", "type = \"InputSettings\"\ndefault_scheme = \"Gamepad\"");
        var result = ProjectSettings.Get<InputSettings>();
        Assert.Equal(AssetId.FromStableName("settings://input"), result.Id);
        Assert.Equal("Gamepad", result.default_scheme);
    }

    [Fact]
    public void PhysicsSettings3D_DefaultValues()
    {
        var s = new PhysicsSettings3D();
        Assert.Equal(new System.Numerics.Vector3(0f, -9.81f, 0f), s.gravity);
        Assert.Equal(0.016666f, s.fixed_timestep, 5);
        Assert.Equal(4, s.velocity_iterations);
        Assert.Equal(1, s.stabilization_iterations);
        Assert.True(s.ccd_enabled);
        Assert.Equal(0.1f, s.sleep_linear_threshold);
        Assert.Equal(0.1f, s.sleep_angular_threshold);
        Assert.Equal(2.0f, s.sleep_time_threshold);
        Assert.Equal(0.5f, s.default_friction);
        Assert.Equal(0.0f, s.default_restitution);
        Assert.Equal(CombineMode.Average, s.friction_combine);
        Assert.Equal(CombineMode.Average, s.restitution_combine);
    }

    [Fact]
    public void PhysicsSettings2D_DefaultValues()
    {
        var s = new PhysicsSettings2D();
        Assert.Equal(new System.Numerics.Vector2(0f, -9.81f), s.gravity);
        Assert.Equal(0.1f, s.sleep_linear_threshold);
        Assert.Equal(CombineMode.Average, s.friction_combine);
        Assert.Equal(CombineMode.Average, s.restitution_combine);
    }

    [Fact]
    public void PhysicsSettings_LoadTypedCombineModes()
    {
        DataBridge.ClearCache();

        LoadDataAsset(
            "settings://physics",
            "type = \"PhysicsSettings3D\"\nfriction_combine = 2\nrestitution_combine = 3");
        LoadDataAsset(
            "settings://physics2d",
            "type = \"PhysicsSettings2D\"\nfriction_combine = 1\nrestitution_combine = 2");

        var physics3d = ProjectSettings.Get<PhysicsSettings3D>();
        var physics2d = ProjectSettings.Get<PhysicsSettings2D>();

        Assert.Equal(CombineMode.Maximum, physics3d.friction_combine);
        Assert.Equal(CombineMode.Multiply, physics3d.restitution_combine);
        Assert.Equal(CombineMode.Minimum, physics2d.friction_combine);
        Assert.Equal(CombineMode.Maximum, physics2d.restitution_combine);
    }

    [Fact]
    public void LayerSettings_DefaultValues()
    {
        var s = new LayerSettings();
        Assert.StartsWith("Default,", s.layer_names);
        Assert.Equal(32, s.collision_matrix_3d.Length);
        Assert.Equal(32, s.collision_matrix_2d.Length);
        Assert.Equal(0xFFFFFFFFL, s.collision_matrix_3d[0]);
        Assert.Equal(0xFFFFFFFFL, s.collision_matrix_2d[31]);
    }

    [Fact]
    public void AudioMixerSettings_DefaultValues()
    {
        var s = new AudioMixerSettings();
        Assert.Equal(48000, s.sample_rate);
        Assert.Equal(512, s.buffer_size);
        Assert.Equal(64, s.physical_voices);
        Assert.Equal(512, s.virtual_voices);
        Assert.Equal(343.0f, s.speed_of_sound);
    }

    [Fact]
    public void TerrainSettings_DefaultValues()
    {
        var s = new TerrainSettings();
        Assert.Equal(4, s.grid_size_x);
        Assert.Equal(256.0f, s.tile_world_size);
        Assert.Equal(513, s.heightmap_resolution);
        Assert.Equal("R16Unorm", s.heightmap_format);
    }

    [Fact]
    public void TomlReader_ToLongArray()
    {
        var list = new System.Collections.Generic.List<object> { 1L, 2L, 3L };
        var result = DataValueReader.ToLongArray(list);
        Assert.Equal(new long[] { 1, 2, 3 }, result);
    }

    [Fact]
    public void TomlReader_ToIntArray()
    {
        var list = new System.Collections.Generic.List<object> { 10L, 20L, 30L };
        var result = DataValueReader.ToIntArray(list);
        Assert.Equal(new int[] { 10, 20, 30 }, result);
    }

    [Fact]
    public void TomlReader_ToFloatArray()
    {
        var list = new System.Collections.Generic.List<object> { 1.5, 2.5, 3.5 };
        var result = DataValueReader.ToFloatArray(list);
        Assert.Equal(3, result.Length);
        Assert.Equal(1.5f, result[0], 5);
        Assert.Equal(2.5f, result[1], 5);
        Assert.Equal(3.5f, result[2], 5);
    }

    [Fact]
    public void InputSettings_DefaultValues()
    {
        var s = new InputSettings();
        Assert.Equal("KeyboardMouse", s.default_scheme);
        Assert.Equal(120, s.log_capacity);
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_DefaultValues()
    {
        var s = new AcaciaRenderPipelineAsset();

        Assert.Equal("", s.default_camera3d_renderer);
        Assert.Equal("", s.default_camera2d_renderer);
        Assert.True(s.DefaultCameraRenderer3D.IsEmpty);
        Assert.True(s.DefaultCameraRenderer2D.IsEmpty);

        var renderer3DId = AssetId.New();
        s.DefaultCameraRenderer3D = AssetRef<AcaciaRendererAsset3D>.From(renderer3DId);
        Assert.Equal(renderer3DId.ToString(), s.default_camera3d_renderer);
        Assert.Equal(renderer3DId, s.DefaultCameraRenderer3D.Id);
        Assert.Equal(renderer3DId, s.DefaultRendererFor(AcaciaRenderSourceKind.Camera3D).Id);

        var renderer2DId = AssetId.New();
        s.DefaultCameraRenderer2D = AssetRef<AcaciaRendererAsset2D>.From(renderer2DId);
        Assert.Equal(renderer2DId.ToString(), s.default_camera2d_renderer);
        Assert.Equal(renderer2DId, s.DefaultCameraRenderer2D.Id);
        Assert.Equal(renderer2DId, s.DefaultRendererFor(AcaciaRenderSourceKind.Camera2D).Id);

        s.DefaultCameraRenderer3D = AssetRef<AcaciaRendererAsset3D>.Empty;
        s.DefaultCameraRenderer2D = AssetRef<AcaciaRendererAsset2D>.Empty;
        Assert.Equal("", s.default_camera3d_renderer);
        Assert.Equal("", s.default_camera2d_renderer);
    }

    [Fact]
    public void AcaciaRendererAsset3D_DefaultValues()
    {
        var s = new AcaciaRendererAsset3D();

        Assert.Equal(AcaciaRendererPath3D.Forward, s.rendering_path);
        Assert.Equal(AcaciaRendererPath3D.Forward, s.RenderingPath);
        Assert.Equal(1.0f, s.render_scale, 5);
        Assert.Equal(1.0f, s.RenderScale, 5);
        Assert.Equal(AcaciaHdrRenderTargetFormat.Rgba16Float, s.hdr_format);
        Assert.Equal(AcaciaHdrRenderTargetFormat.Rgba16Float, s.HdrFormat);
        Assert.Equal(AcaciaLdrRenderTargetFormat.Rgba8UnormSrgb, s.ldr_format);
        Assert.Equal(AcaciaLdrRenderTargetFormat.Rgba8UnormSrgb, s.LdrFormat);
        Assert.Equal(AcaciaDepthRenderTargetFormat.Depth32Float, s.depth_format);
        Assert.Equal(AcaciaDepthRenderTargetFormat.Depth32Float, s.DepthFormat);
        Assert.Equal(1, s.sample_count);
        Assert.Equal(1, s.SampleCount);
        Assert.Equal(AcaciaMsaaSampleCount.One, s.MsaaSampleCount);
        Assert.Empty(s.feature_assets);
        Assert.Empty(s.FeatureAssets);
    }

    [Fact]
    public void AcaciaRendererAsset3D_TypedApiWrapsSerializedFields()
    {
        var gbufferId = AssetId.New();
        var tonemapId = AssetId.New();
        var s = new AcaciaRendererAsset3D
        {
            RenderingPath = AcaciaRendererPath3D.Deferred,
            RenderScale = 0.5f,
            HdrFormat = AcaciaHdrRenderTargetFormat.Rgba32Float,
            LdrFormat = AcaciaLdrRenderTargetFormat.Bgra8UnormSrgb,
            DepthFormat = AcaciaDepthRenderTargetFormat.Depth24PlusStencil8,
            MsaaSampleCount = AcaciaMsaaSampleCount.One,
        };

        s.SetFeatureAssets(
            AssetRef<AcaciaRendererFeatureAsset>.From(gbufferId),
            AssetRef<AcaciaRendererFeatureAsset>.From(tonemapId));

        Assert.Equal(AcaciaRendererPath3D.Deferred, s.rendering_path);
        Assert.Equal(0.5f, s.render_scale, 5);
        Assert.Equal(AcaciaHdrRenderTargetFormat.Rgba32Float, s.hdr_format);
        Assert.Equal(AcaciaLdrRenderTargetFormat.Bgra8UnormSrgb, s.ldr_format);
        Assert.Equal(AcaciaDepthRenderTargetFormat.Depth24PlusStencil8, s.depth_format);
        Assert.Equal(1, s.sample_count);
        Assert.Equal(new[] { gbufferId.ToString(), tonemapId.ToString() }, s.feature_assets);
        Assert.Equal(new[] { gbufferId, tonemapId }, s.FeatureAssets.Select(asset => asset.Id).ToArray());

        s.ClearFeatureAssets();
        Assert.Empty(s.feature_assets);
    }

    [Fact]
    public void AcaciaRendererAsset3D_PipelineConfigPayloadSerializesRenderTargetSettings()
    {
        var s = new AcaciaRendererAsset3D
        {
            render_scale = 0.75f,
            hdr_format = AcaciaHdrRenderTargetFormat.Rg11B10Ufloat,
            ldr_format = AcaciaLdrRenderTargetFormat.Bgra8Unorm,
            depth_format = AcaciaDepthRenderTargetFormat.Depth24Plus,
        };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var target = TestDataPayload.Table(config, "render_target");
        Assert.Equal("AcaciaRendererAsset3D", config["type"]);
        Assert.Equal(0L, config["rendering_path"]);
        Assert.Equal(0.75, Assert.IsType<double>(target["render_scale"]), 5);
        Assert.Equal("rg11b10_ufloat", target["hdr_format"]);
        Assert.Equal("bgra8_unorm", target["ldr_format"]);
        Assert.Equal("depth24_plus", target["depth_format"]);
        Assert.Equal(1L, target["sample_count"]);
    }

    [Theory]
    [InlineData(AcaciaRendererPath3D.Forward, 0)]
    [InlineData(AcaciaRendererPath3D.ForwardPlus, 1)]
    [InlineData(AcaciaRendererPath3D.Deferred, 2)]
    public void AcaciaRendererAsset3D_PipelineConfigPayloadEmitsRenderingPath(
        AcaciaRendererPath3D path, int expected)
    {
        var s = new AcaciaRendererAsset3D { RenderingPath = path };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        Assert.Equal((long)expected, config["rendering_path"]);
    }

    [Fact]
    public void AcaciaRendererAsset3D_PipelineConfigPayloadPreservesOrderAndEnabledState()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"\norder = 1");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\nenabled = false\norder = 2");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { compositeId.ToString(), opaqueId.ToString() },
        };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var features = TestDataPayload.Array(config, "features")
            .Select(Assert.IsType<Dictionary<string, object>>)
            .ToArray();
        Assert.Equal("acacia::opaque_unlit", features[0]["id"]);
        Assert.Equal(true, features[0]["enabled"]);
        Assert.Equal("acacia::composite", features[1]["id"]);
        Assert.Equal(false, features[1]["enabled"]);
    }

    [Fact]
    public void AcaciaRendererAsset3D_PipelineConfigPayloadUsesFeatureAssetsAndSettings()
    {
        DataBridge.ClearCache();
        var shadowId = AssetId.New();
        var tonemapId = AssetId.New();
        LoadDataAsset(
            shadowId.ToString(),
            "type = \"AcaciaShadowFeature\"\norder = 1\natlas_size = 2048\ncascade_count = 2");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\nenabled = false\norder = 2\nexposure = 1.25\ncontrast = 0.9");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { tonemapId.ToString(), shadowId.ToString() },
        };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var shadow = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::shadow_csm"),
            "settings");
        var tonemap = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::tonemap"),
            "settings");
        Assert.Equal(2048L, shadow["atlas_size"]);
        Assert.Equal(2L, shadow["cascade_count"]);
        Assert.Equal(100.0, Assert.IsType<double>(shadow["max_distance"]), 5);
        Assert.Equal(1.25, Assert.IsType<double>(tonemap["exposure"]), 5);
        Assert.Equal(0.9, Assert.IsType<double>(tonemap["contrast"]), 5);
        Assert.Equal(false, TestDataPayload.Feature(config, "acacia::tonemap")["enabled"]);
    }

    [Fact]
    public void AcaciaRendererAsset3D_PipelineConfigPayloadSerializesShadowAndTonemapSettings()
    {
        DataBridge.ClearCache();
        var shadowId = AssetId.New();
        var tonemapId = AssetId.New();
        LoadDataAsset(
            shadowId.ToString(),
            "type = \"AcaciaShadowFeature\"\natlas_size = 4096\ncascade_count = 3\nmax_distance = 250.0\ndepth_bias = 0.01\nslope_bias = 0.02\nnormal_bias = 0.03\nfilter_radius = 2\ncascade_split_lambda = 0.75\nquality = 2");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\nexposure = 1.5\ncontrast = 1.2\norder = 1");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { shadowId.ToString(), tonemapId.ToString() },
        };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var shadow = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::shadow_csm"),
            "settings");
        var tonemap = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::tonemap"),
            "settings");
        Assert.Equal(4096L, shadow["atlas_size"]);
        Assert.Equal(3L, shadow["cascade_count"]);
        Assert.Equal(250.0, Assert.IsType<double>(shadow["max_distance"]), 5);
        Assert.Equal(0.01, Assert.IsType<double>(shadow["depth_bias"]), 5);
        Assert.Equal(1.5, Assert.IsType<double>(tonemap["exposure"]), 5);
        Assert.Equal(1.2, Assert.IsType<double>(tonemap["contrast"]), 5);
    }

    [Fact]
    public void AcaciaRendererAsset3D_PipelineConfigPayloadSerializesNativePostFeature()
    {
        DataBridge.ClearCache();
        var bloomId = AssetId.New();
        LoadDataAsset(
            bloomId.ToString(),
            "type = \"AcaciaBloomFeature\"\nthreshold = 1.25\nintensity = 0.9\nscatter = 0.35\nmax_iterations = 5");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { bloomId.ToString() },
        };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::bloom"),
            "settings");
        Assert.Equal(1.25, Assert.IsType<double>(settings["threshold"]), 5);
        Assert.Equal(0.9, Assert.IsType<double>(settings["intensity"]), 5);
        Assert.Equal(0.35, Assert.IsType<double>(settings["scatter"]), 5);
        Assert.Equal(5L, settings["max_iterations"]);
    }

    [Fact]
    public void AcaciaRendererAsset3D_PipelineConfigPayloadSerializesSkyboxCubemapSettings()
    {
        DataBridge.ClearCache();
        var skyboxId = AssetId.New();
        LoadDataAsset(
            skyboxId.ToString(),
            "type = \"AcaciaSkyboxFeature\"\nintensity = 1.5\nface_px = \"project://assets/sky/px.png\"\nface_nx = \"project://assets/sky/nx.png\"\nface_py = \"project://assets/sky/py.png\"\nface_ny = \"project://assets/sky/ny.png\"\nface_pz = \"project://assets/sky/pz.png\"\nface_nz = \"project://assets/sky/nz.png\"");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { skyboxId.ToString() },
        };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::skybox"),
            "settings");
        Assert.Equal(1.5, Assert.IsType<double>(settings["intensity"]), 5);
        Assert.Equal("project://assets/sky/px.png", settings["face_px"]);
        Assert.Equal("project://assets/sky/nz.png", settings["face_nz"]);
    }

    [Fact]
    public void AcaciaRendererAsset3D_PipelineConfigPayloadOmitsUnsetSkyboxFaces()
    {
        DataBridge.ClearCache();
        var skyboxId = AssetId.New();
        LoadDataAsset(
            skyboxId.ToString(),
            "type = \"AcaciaSkyboxFeature\"");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { skyboxId.ToString() },
        };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::skybox"),
            "settings");
        Assert.Equal(1.0, Assert.IsType<double>(settings["intensity"]), 5);
        Assert.DoesNotContain("face_px", settings.Keys);
    }

    [Fact]
    public void AcaciaSkyboxFeature_ValidateRejectsPartialFacesAndBadIntensity()
    {
        DataBridge.ClearCache();
        var skyboxId = AssetId.New();
        LoadDataAsset(
            skyboxId.ToString(),
            "type = \"AcaciaSkyboxFeature\"\nintensity = -1.0\nface_px = \"project://assets/sky/px.png\"");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { skyboxId.ToString() },
        };

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains("intensity", StringComparison.Ordinal));
        Assert.Contains(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains("face_nx", StringComparison.Ordinal));
        Assert.Contains(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains("face_nz", StringComparison.Ordinal));
        Assert.DoesNotContain(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains("'face_px'", StringComparison.Ordinal));
    }

    [Fact]
    public void AcaciaRendererAsset3D_PipelineConfigPayloadSerializesIndirectDrawFeature()
    {
        DataBridge.ClearCache();
        var indirectId = AssetId.New();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            indirectId.ToString(),
            "type = \"AcaciaIndirectDrawFeature\"\nmax_draws = 512\ncompact_draws = true");
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"\norder = 1");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\norder = 2");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\norder = 3");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[]
            {
                indirectId.ToString(),
                opaqueId.ToString(),
                tonemapId.ToString(),
                compositeId.ToString(),
            },
        };

        var diagnostics = s.Validate();
        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());

        Assert.Empty(diagnostics);
        var settings = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::indirect_draw"),
            "settings");
        Assert.Equal(512L, settings["max_draws"]);
        Assert.Equal(true, settings["compact_draws"]);
    }

    [Fact]
    public void AcaciaRenderPipeline_LoadProjectCameraRenderer_ThrowsWhenUnset()
    {
        DataBridge.ClearCache();

        Assert.Throws<InvalidOperationException>(
            () => AcaciaRenderPipeline.LoadProjectCameraRenderer(AcaciaRenderSourceKind.Camera3D));
    }

    [Fact]
    public void AcaciaRenderPipeline_LoadProjectCameraRenderer_LoadsConfiguredRenderer()
    {
        DataBridge.ClearCache();
        var rendererId = AssetId.New();
        var gbufferId = AssetId.New();
        var tonemapId = AssetId.New();
        LoadDataAsset(
            gbufferId.ToString(),
            "type = \"AcaciaGBufferFeature\"");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\norder = 1");
        LoadDataAsset(
            rendererId.ToString(),
            $"type = \"AcaciaRendererAsset3D\"\nfeature_assets = [\"{gbufferId}\", \"{tonemapId}\"]");
        LoadDataAsset(
            "settings://render_pipeline",
            $"type = \"AcaciaRenderPipelineAsset\"\ndefault_camera3d_renderer = \"{rendererId}\"");

        var renderer = AcaciaRenderPipeline.LoadProjectCameraRenderer(AcaciaRenderSourceKind.Camera3D);

        Assert.Equal(rendererId, renderer.Id);
        Assert.Equal(new[] { gbufferId.ToString(), tonemapId.ToString() }, renderer.feature_assets);
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateAcceptsForwardFeatureSet()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\norder = 1");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\norder = 2");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString() },
        };

        Assert.Empty(s.Validate());
    }

    [Fact]
    public void AcaciaRendererAsset2D_ValidateAccepts2DFeatureSet()
    {
        DataBridge.ClearCache();
        var render2dId = AssetId.New();
        var overlayId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            render2dId.ToString(),
            "type = \"AcaciaRenderFeature2D\"");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\norder = 1");
        LoadDataAsset(
            overlayId.ToString(),
            "type = \"AcaciaUiOverlayFeature\"\norder = 2");
        var s = new AcaciaRendererAsset2D
        {
            feature_assets = new[] { render2dId.ToString(), compositeId.ToString(), overlayId.ToString() },
        };

        Assert.Empty(s.Validate());
    }
}
