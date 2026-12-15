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
        var physics = ProjectSettings.Get<PhysicsSettings3DAsset>();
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
        var first = ProjectSettings.Get<InputSettingsAsset>();
        Assert.Equal(120, first.log_capacity);

        LoadDataAsset("settings://input", "type = \"InputSettingsAsset\"\nlog_capacity = 44");
        var result = ProjectSettings.Get<InputSettingsAsset>();
        Assert.Equal(AssetId.FromStableName("settings://input"), result.Id);
        Assert.Equal(44, result.log_capacity);
    }

    [Fact]
    public void PhysicsSettings3DAsset_DefaultValues()
    {
        var s = new PhysicsSettings3DAsset();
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
    public void PhysicsSettings2DAsset_DefaultValues()
    {
        var s = new PhysicsSettings2DAsset();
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
            "type = \"PhysicsSettings3DAsset\"\nfriction_combine = 2\nrestitution_combine = 3");
        LoadDataAsset(
            "settings://physics2d",
            "type = \"PhysicsSettings2DAsset\"\nfriction_combine = 1\nrestitution_combine = 2");

        var physics3d = ProjectSettings.Get<PhysicsSettings3DAsset>();
        var physics2d = ProjectSettings.Get<PhysicsSettings2DAsset>();

        Assert.Equal(CombineMode.Maximum, physics3d.friction_combine);
        Assert.Equal(CombineMode.Multiply, physics3d.restitution_combine);
        Assert.Equal(CombineMode.Minimum, physics2d.friction_combine);
        Assert.Equal(CombineMode.Maximum, physics2d.restitution_combine);
    }

    [Fact]
    public void RenderAndCollisionSettings_HaveIndependentDefaults()
    {
        var render = new RenderLayerSettingsAsset();
        var collision = new CollisionSettingsAsset();
        render.layer_names = "Default,UI";
        Assert.StartsWith("Default,", collision.layer_names);
        Assert.Empty(collision.presets);
        Assert.Equal(1u, CollisionFilter.Default.Membership.Value);
        Assert.Equal(uint.MaxValue, CollisionFilter.Default.Mask.Value);
    }

    [Fact]
    public void AudioMixerSettingsAsset_DefaultValues()
    {
        var s = new AudioMixerSettingsAsset();
        Assert.Equal(48000, s.sample_rate);
        Assert.Equal(512, s.buffer_size);
        Assert.Equal(64, s.physical_voices);
        Assert.Equal(512, s.virtual_voices);
        Assert.Equal(343.0f, s.speed_of_sound);
    }

    [Fact]
    public void TerrainSettingsAsset_DefaultValues()
    {
        var s = new TerrainSettingsAsset();
        Assert.Equal(4, s.grid_size_x);
        Assert.Equal(256.0f, s.tile_world_size);
        Assert.Equal(513, s.heightmap_resolution);
        Assert.Equal("R16Unorm", s.heightmap_format);
    }

    [Fact]
    public void InputSettingsAsset_DefaultValues()
    {
        var s = new InputSettingsAsset();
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
        Assert.Equal(1.0f, s.render_scale, 5);
        Assert.Equal(1.0f, s.RenderScale, 5);
        Assert.Equal(HdrRenderTargetFormat.Rgba16Float, s.hdr_format);
        Assert.Equal(HdrRenderTargetFormat.Rgba16Float, s.HdrFormat);
        Assert.Equal(LdrRenderTargetFormat.Rgba8UnormSrgb, s.ldr_format);
        Assert.Equal(LdrRenderTargetFormat.Rgba8UnormSrgb, s.LdrFormat);
        Assert.Equal(DepthRenderTargetFormat.Depth32Float, s.depth_format);
        Assert.Equal(DepthRenderTargetFormat.Depth32Float, s.DepthFormat);
        Assert.Equal(1, s.sample_count);
        Assert.Equal(1, s.SampleCount);
        Assert.Equal(MsaaSampleCount.One, s.MsaaSampleCount);
        Assert.Equal(ExposureMode.Fixed, s.default_camera3d_exposure_mode);
        Assert.Equal(ExposureMode.Fixed, s.DefaultCamera3DExposureMode);

        var renderer3DId = AssetId.New();
        s.DefaultCameraRenderer3D = AssetRef<AcaciaRenderer3DAsset>.From(renderer3DId);
        Assert.Equal(renderer3DId.ToString(), s.default_camera3d_renderer);
        Assert.Equal(renderer3DId, s.DefaultCameraRenderer3D.Id);
        Assert.Equal(renderer3DId, s.DefaultRendererFor(CameraSourceKind.Camera3D).Id);

        var renderer2DId = AssetId.New();
        s.DefaultCameraRenderer2D = AssetRef<AcaciaRenderer2DAsset>.From(renderer2DId);
        Assert.Equal(renderer2DId.ToString(), s.default_camera2d_renderer);
        Assert.Equal(renderer2DId, s.DefaultCameraRenderer2D.Id);
        Assert.Equal(renderer2DId, s.DefaultRendererFor(CameraSourceKind.Camera2D).Id);

        s.DefaultCameraRenderer3D = AssetRef<AcaciaRenderer3DAsset>.Empty;
        s.DefaultCameraRenderer2D = AssetRef<AcaciaRenderer2DAsset>.Empty;
        Assert.Equal("", s.default_camera3d_renderer);
        Assert.Equal("", s.default_camera2d_renderer);
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_TypedApiWrapsSerializedFields()
    {
        var s = new AcaciaRenderPipelineAsset
        {
            RenderScale = 0.5f,
            HdrFormat = HdrRenderTargetFormat.Rgba32Float,
            LdrFormat = LdrRenderTargetFormat.Bgra8UnormSrgb,
            DepthFormat = DepthRenderTargetFormat.Depth24PlusStencil8,
            MsaaSampleCount = MsaaSampleCount.Four,
            DefaultCamera3DExposureMode = ExposureMode.Automatic,
        };

        Assert.Equal(0.5f, s.render_scale, 5);
        Assert.Equal(HdrRenderTargetFormat.Rgba32Float, s.hdr_format);
        Assert.Equal(LdrRenderTargetFormat.Bgra8UnormSrgb, s.ldr_format);
        Assert.Equal(DepthRenderTargetFormat.Depth24PlusStencil8, s.depth_format);
        Assert.Equal(4, s.sample_count);
        Assert.Equal(ExposureMode.Automatic, s.default_camera3d_exposure_mode);
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_ReadsTheProjectExposureModeOrdinal()
    {
        DataBridge.ClearCache();
        LoadDataAsset(
            "settings://render_pipeline",
            "type = \"AcaciaRenderPipelineAsset\"\ndefault_camera3d_exposure_mode = 1");

        var settings = ProjectSettings.Get<AcaciaRenderPipelineAsset>();

        Assert.Equal(ExposureMode.Automatic, settings.DefaultCamera3DExposureMode);
        Assert.True(settings.DefaultCameraRenderer3D.IsEmpty);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_DefaultValues()
    {
        var s = new AcaciaRenderer3DAsset();

        Assert.Equal(RenderingPath.Deferred, s.rendering_path);
        Assert.Equal(RenderingPath.Deferred, s.RenderingPath);
        Assert.Empty(s.feature_assets);
        Assert.Empty(s.FeatureAssets);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_TypedApiWrapsSerializedFields()
    {
        var gbufferId = AssetId.New();
        var tonemapId = AssetId.New();
        var s = new AcaciaRenderer3DAsset
        {
            RenderingPath = RenderingPath.Deferred,
        };

        s.SetFeatureAssets(
            AssetRef<AcaciaRendererFeatureAsset>.From(gbufferId),
            AssetRef<AcaciaRendererFeatureAsset>.From(tonemapId));

        Assert.Equal(RenderingPath.Deferred, s.rendering_path);
        Assert.Equal(new[] { gbufferId.ToString(), tonemapId.ToString() }, s.feature_assets);
        Assert.Equal(new[] { gbufferId, tonemapId }, s.FeatureAssets.Select(asset => asset.Id).ToArray());

        s.ClearFeatureAssets();
        Assert.Empty(s.feature_assets);
    }

    [Theory]
    [InlineData(RenderingPath.Forward, 0)]
    [InlineData(RenderingPath.ForwardPlus, 1)]
    [InlineData(RenderingPath.Deferred, 2)]
    public void AcaciaRenderer3DAsset_PipelineConfigPayloadEmitsRenderingPath(
        RenderingPath path, int expected)
    {
        var s = new AcaciaRenderer3DAsset { RenderingPath = path };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        Assert.Equal((long)expected, config["rendering_path"]);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_PipelineConfigPayloadPreservesOrderAndEnabledState()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeatureAsset\"\norder = 1");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeatureAsset\"\nenabled = false\norder = 2");
        var s = new AcaciaRenderer3DAsset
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
    public void AcaciaRenderer3DAsset_PipelineConfigPayloadUsesFeatureAssetsAndSettings()
    {
        DataBridge.ClearCache();
        var shadowId = AssetId.New();
        var tonemapId = AssetId.New();
        LoadDataAsset(
            shadowId.ToString(),
            "type = \"AcaciaShadowFeatureAsset\"\norder = 1\natlas_size = 2048\ncascade_count = 2");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeatureAsset\"\nenabled = false\norder = 2\ncontrast = 0.9");
        var s = new AcaciaRenderer3DAsset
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
        Assert.Equal(0.9, Assert.IsType<double>(tonemap["contrast"]), 5);
        Assert.Equal(false, TestDataPayload.Feature(config, "acacia::tonemap")["enabled"]);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_PipelineConfigPayloadSerializesShadowAndTonemapSettings()
    {
        DataBridge.ClearCache();
        var shadowId = AssetId.New();
        var tonemapId = AssetId.New();
        LoadDataAsset(
            shadowId.ToString(),
            "type = \"AcaciaShadowFeatureAsset\"\natlas_size = 4096\ncascade_count = 3\nmax_distance = 250.0\ndepth_bias = 0.01\nslope_bias = 0.02\nnormal_bias = 0.03\nfilter = 2\ncascade_split_lambda = 0.75\nquality = 2");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeatureAsset\"\ncontrast = 1.2\norder = 1");
        var s = new AcaciaRenderer3DAsset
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
        Assert.Equal(2L, shadow["filter"]);
        Assert.Equal(3L, shadow["cascade_count"]);
        Assert.Equal(250.0, Assert.IsType<double>(shadow["max_distance"]), 5);
        Assert.Equal(0.01, Assert.IsType<double>(shadow["depth_bias"]), 5);
        Assert.Equal(1.2, Assert.IsType<double>(tonemap["contrast"]), 5);
    }

    [Fact]
    public void AcaciaTonemapFeatureAsset_PipelineSettingsCarryNoExposure()
    {
        DataBridge.ClearCache();
        var tonemapId = AssetId.New();
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeatureAsset\"\ncontrast = 0.9");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { tonemapId.ToString() },
        };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var tonemap = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::tonemap"),
            "settings");

        Assert.Equal(new[] { "contrast" }, tonemap.Keys.Order(StringComparer.Ordinal).ToArray());

        foreach (byte[] payload in new[]
        {
            AcaciaRenderer3DAsset.CreateForwardDefaultConfigPayload(),
            AcaciaRenderer3DAsset.CreateForwardPlusDefaultConfigPayload(),
            AcaciaRenderer3DAsset.CreateDeferredDefaultConfigPayload(),
        })
        {
            var defaults = TestDataPayload.Table(
                TestDataPayload.Feature(TestDataPayload.DecodeTable(payload), "acacia::tonemap"),
                "settings");
            Assert.Equal(new[] { "contrast" }, defaults.Keys.Order(StringComparer.Ordinal).ToArray());
        }
    }

    [Fact]
    public void AcaciaRenderer3DAsset_PipelineConfigPayloadSerializesNativePostFeature()
    {
        DataBridge.ClearCache();
        var bloomId = AssetId.New();
        LoadDataAsset(
            bloomId.ToString(),
            "type = \"AcaciaBloomFeatureAsset\"\n"
            + "threshold = 1.25\nintensity = 0.9\nscatter = 0.35\nmax_iterations = 5");
        var s = new AcaciaRenderer3DAsset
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
    public void AcaciaRenderer3DAsset_PipelineConfigPayloadCarriesSkyQualityWithoutSceneContent()
    {
        // The cubemap sky is authored on the scene with SkyCubemap; the
        // sky feature authors capability and quality.
        DataBridge.ClearCache();
        var skyboxId = AssetId.New();
        LoadDataAsset(
            skyboxId.ToString(),
            "type = \"AcaciaSkyFeatureAsset\"");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { skyboxId.ToString() },
        };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::sky"),
            "settings");
        Assert.Equal(32L, settings["aerial_slices"]);
        Assert.Equal(0L, settings["environment_update"]);
        Assert.Equal(0L, settings["clouds_quality"]);
        foreach (var key in new[] { "face_px", "face_nx", "face_py", "face_ny", "face_pz", "face_nz", "intensity", "luminance", "rotation" })
            Assert.False(settings.ContainsKey(key));
    }

    [Fact]
    public void AcaciaRenderer3DAsset_PipelineConfigPayloadSerializesIndirectDrawFeature()
    {
        DataBridge.ClearCache();
        var indirectId = AssetId.New();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            indirectId.ToString(),
            "type = \"AcaciaIndirectDrawFeatureAsset\"\nmax_draws = 512\ncompact_draws = true");
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeatureAsset\"\norder = 1");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeatureAsset\"\norder = 2");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeatureAsset\"\norder = 3");
        var s = new AcaciaRenderer3DAsset
        {
            rendering_path = RenderingPath.Forward,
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
            () => AcaciaRenderPipeline.LoadProjectCameraRenderer(CameraSourceKind.Camera3D));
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
            "type = \"AcaciaGBufferFeatureAsset\"");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeatureAsset\"\norder = 1");
        LoadDataAsset(
            rendererId.ToString(),
            $"type = \"AcaciaRenderer3DAsset\"\nfeature_assets = [\"{gbufferId}\", \"{tonemapId}\"]");
        LoadDataAsset(
            "settings://render_pipeline",
            $"type = \"AcaciaRenderPipelineAsset\"\ndefault_camera3d_renderer = \"{rendererId}\"");

        var renderer = AcaciaRenderPipeline.LoadProjectCameraRenderer(CameraSourceKind.Camera3D);

        Assert.Equal(rendererId, renderer.Id);
        Assert.Equal(new[] { gbufferId.ToString(), tonemapId.ToString() }, renderer.feature_assets);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateAcceptsForwardFeatureSet()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeatureAsset\"");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeatureAsset\"\norder = 1");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeatureAsset\"\norder = 2");
        var s = new AcaciaRenderer3DAsset
        {
            rendering_path = RenderingPath.Forward,
            feature_assets = new[] { opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString() },
        };

        Assert.Empty(s.Validate());
    }

    [Fact]
    public void AcaciaRenderer2DAsset_ValidateAccepts2DFeatureSet()
    {
        DataBridge.ClearCache();
        var spritesId = AssetId.New();
        var overlayId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            spritesId.ToString(),
            "type = \"AcaciaSpritesFeatureAsset\"");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeatureAsset\"\norder = 1");
        LoadDataAsset(
            overlayId.ToString(),
            "type = \"AcaciaUIOverlayFeatureAsset\"\norder = 2");
        var s = new AcaciaRenderer2DAsset
        {
            feature_assets = new[] { spritesId.ToString(), compositeId.ToString(), overlayId.ToString() },
        };

        Assert.Empty(s.Validate());
    }
}
