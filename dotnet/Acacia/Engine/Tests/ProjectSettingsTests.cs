using Acacia.Engine.Audio;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Engine.Physics;
using Acacia.Engine.Physics2D;
using Acacia.Engine.Physics3D;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void Get_ReturnsDefaults_WhenNotLoaded()
    {
        DataBridge.ClearCache();
        var physics = ProjectSettings.Get<PhysicsSettings3DAsset>();
        Assert.Equal(AssetId.FromStableName("settings://physics3d"), physics.Id);
        Assert.Equal(1f / 60f, physics.FixedTimestep);
        Assert.Equal(4, physics.VelocityIterations);
    }

    [Fact]
    public void Get_ThrowsForNonSettingsType()
    {
        Assert.Throws<InvalidOperationException>(() => ProjectSettings.Get<TestDataAsset>());
    }

    [Fact]
    public void RegisterProjectSettings_RejectsDuplicateDifferentClass_NamingBothTypes()
    {
        const string key = "unit_test_dup_key";
        DataAssetRegistration.RegisterProjectSettings<DuplicateSettingsA>(key, nameof(DuplicateSettingsA));
        try
        {
            // Re-registering the same class for the same key is idempotent.
            DataAssetRegistration.RegisterProjectSettings<DuplicateSettingsA>(key, nameof(DuplicateSettingsA));
            var error = Assert.Throws<InvalidOperationException>(() =>
                DataAssetRegistration.RegisterProjectSettings<DuplicateSettingsB>(key, nameof(DuplicateSettingsB))
            );
            Assert.Contains(nameof(DuplicateSettingsA), error.Message);
            Assert.Contains(nameof(DuplicateSettingsB), error.Message);
            Assert.Contains(key, error.Message);
        }
        finally
        {
            ProjectSettings.UnregisterForTests<DuplicateSettingsA>(key, nameof(DuplicateSettingsA));
        }
    }

    [Fact]
    public void RegisterProjectSettings_RejectsAnotherClassClaimingEngineKey_NamingBothTypes()
    {
        var error = Assert.Throws<InvalidOperationException>(() =>
            DataAssetRegistration.RegisterProjectSettings<RoguePlayerSettings>("player", nameof(RoguePlayerSettings))
        );
        Assert.Contains(nameof(PlayerSettingsAsset), error.Message);
        Assert.Contains(nameof(RoguePlayerSettings), error.Message);
        Assert.Contains("player", error.Message);
    }

    [Fact]
    public void Get_ReturnsCachedInstance()
    {
        DataBridge.ClearCache();

        // First call returns a new default
        var first = ProjectSettings.Get<InputSettingsAsset>();
        Assert.Equal(120, first.LogCapacity);

        LoadDataAsset("settings://input", "type = \"acacia.input.inputsettings\"\nlog_capacity = 44");
        var result = ProjectSettings.Get<InputSettingsAsset>();
        Assert.Equal(AssetId.FromStableName("settings://input"), result.Id);
        Assert.Equal(44, result.LogCapacity);
    }

    [Fact]
    public void PhysicsSettings3DAsset_DefaultValues()
    {
        var s = new PhysicsSettings3DAsset();
        Assert.Equal(new System.Numerics.Vector3(0f, -9.81f, 0f), s.Gravity);
        Assert.Equal(1f / 60f, s.FixedTimestep);
        Assert.Equal(4, s.VelocityIterations);
        Assert.Equal(1, s.PositionIterations);
        Assert.Equal(100f, s.MaxVelocity);
        Assert.Equal(0.01f, s.LinearSleepThreshold);
        Assert.Equal(0.01f, s.AngularSleepThreshold);
        Assert.Equal(2f, s.SleepTimeThreshold);
        Assert.True(s.CcdEnabled);
        Assert.True(s.QueriesHitTriggers);
    }

    [Fact]
    public void PhysicsSettings2DAsset_DefaultValues()
    {
        var s = new PhysicsSettings2DAsset();
        Assert.Equal(new System.Numerics.Vector2(0f, -9.81f), s.Gravity);
        Assert.Equal(1f / 60f, s.FixedTimestep);
        Assert.Equal(SimulationMode.FixedUpdate, s.SimulationMode);
        Assert.Equal(4, s.VelocityIterations);
        Assert.Equal(1, s.PositionIterations);
    }

    [Fact]
    public void RenderAndCollisionSettings_HaveIndependentDefaults()
    {
        var render = new RenderLayerSettingsAsset { LayerNames = "Default,UI" };
        var collision = new CollisionSettingsAsset();
        Assert.Equal("Default,UI", render.LayerNames);
        Assert.StartsWith("Default,", collision.LayerNames);
        Assert.Empty(collision.Presets);
        Assert.Equal(1u, CollisionFilter.Default.Membership.Value);
        Assert.Equal(uint.MaxValue, CollisionFilter.Default.Mask.Value);
    }

    [Fact]
    public void AudioMixerSettingsAsset_DefaultValues()
    {
        var s = new AudioMixerSettingsAsset();
        Assert.Equal(48000, s.SampleRate);
        Assert.Equal(512, s.BufferSize);
        Assert.Equal(64, s.PhysicalVoices);
        Assert.Equal(512, s.VirtualVoices);
        Assert.Equal(343.0f, s.SpeedOfSound);
    }

    [Fact]
    public void InputSettingsAsset_DefaultValues()
    {
        var s = new InputSettingsAsset();
        Assert.Equal(120, s.LogCapacity);
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_DefaultValues()
    {
        var s = new AcaciaRenderPipelineAsset();

        Assert.True(s.DefaultCameraRenderer3D.IsEmpty);
        Assert.True(s.DefaultCameraRenderer2D.IsEmpty);
        Assert.Equal(1.0f, s.RenderScale, 5);
        Assert.Equal(HdrRenderTargetFormat.Rgba16Float, s.HdrFormat);
        Assert.Equal(LdrRenderTargetFormat.Rgba8UnormSrgb, s.LdrFormat);
        Assert.Equal(DepthRenderTargetFormat.Depth32Float, s.DepthFormat);
        Assert.Equal(1, s.SampleCount);
        Assert.Equal(MsaaSampleCount.One, s.MsaaSampleCount);
        Assert.Equal(ExposureMode.Fixed, s.DefaultCamera3DExposureMode);

        var renderer3DId = AssetId.New();
        var renderer2DId = AssetId.New();
        var chosen = new AcaciaRenderPipelineAsset
        {
            DefaultCameraRenderer3D = AssetRef<AcaciaRenderer3DAsset>.From(renderer3DId),
            DefaultCameraRenderer2D = AssetRef<AcaciaRenderer2DAsset>.From(renderer2DId),
        };
        Assert.Equal(renderer3DId, chosen.DefaultCameraRenderer3D.Id);
        Assert.Equal(renderer3DId, chosen.DefaultRendererFor(CameraSourceKind.Camera3D).Id);
        Assert.Equal(renderer2DId, chosen.DefaultCameraRenderer2D.Id);
        Assert.Equal(renderer2DId, chosen.DefaultRendererFor(CameraSourceKind.Camera2D).Id);

        var cleared = new AcaciaRenderPipelineAsset
        {
            DefaultCameraRenderer3D = AssetRef<AcaciaRenderer3DAsset>.Empty,
            DefaultCameraRenderer2D = AssetRef<AcaciaRenderer2DAsset>.Empty,
        };
        Assert.True(cleared.DefaultCameraRenderer3D.IsEmpty);
        Assert.True(cleared.DefaultCameraRenderer2D.IsEmpty);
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

        Assert.Equal(0.5f, s.RenderScale, 5);
        Assert.Equal(HdrRenderTargetFormat.Rgba32Float, s.HdrFormat);
        Assert.Equal(LdrRenderTargetFormat.Bgra8UnormSrgb, s.LdrFormat);
        Assert.Equal(DepthRenderTargetFormat.Depth24PlusStencil8, s.DepthFormat);
        Assert.Equal(4, s.SampleCount);
        Assert.Equal(ExposureMode.Automatic, s.DefaultCamera3DExposureMode);
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_ReadsTheProjectExposureModeOrdinal()
    {
        DataBridge.ClearCache();
        LoadDataAsset(
            "settings://render_pipeline",
            "type = \"acacia.render.renderpipeline\"\ndefault_camera3d_exposure_mode = 1"
        );

        var settings = ProjectSettings.Get<AcaciaRenderPipelineAsset>();

        Assert.Equal(ExposureMode.Automatic, settings.DefaultCamera3DExposureMode);
        Assert.True(settings.DefaultCameraRenderer3D.IsEmpty);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_DefaultValues()
    {
        var s = new AcaciaRenderer3DAsset();

        Assert.Equal(RenderingPath.Deferred, s.RenderingPath);
        Assert.Empty(s.FeatureAssets);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_TypedApiWrapsSerializedFields()
    {
        var gbufferId = AssetId.New();
        var tonemapId = AssetId.New();
        var s = new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Deferred };

        s.SetFeatureAssets(
            AssetRef<AcaciaRenderFeatureAsset>.From(gbufferId),
            AssetRef<AcaciaRenderFeatureAsset>.From(tonemapId)
        );

        Assert.Equal(RenderingPath.Deferred, s.RenderingPath);
        Assert.Equal(new[] { gbufferId, tonemapId }, s.FeatureAssets.Select(asset => asset.Id).ToArray());

        s.ClearFeatureAssets();
        Assert.Empty(s.FeatureAssets);
    }

    [Theory]
    [InlineData(RenderingPath.Deferred, 0)]
    [InlineData(RenderingPath.Forward, 1)]
    [InlineData(RenderingPath.ForwardPlus, 2)]
    public void AcaciaRenderer3DAsset_PipelineConfigPayloadEmitsRenderingPath(RenderingPath path, int expected)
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
        LoadDataAsset(opaqueId.ToString(), "type = \"acacia.render3d.opaquefeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"acacia.post.compositefeature\"\nenabled = false");
        var s = WithFeatures(new AcaciaRenderer3DAsset(), new[] { opaqueId.ToString(), compositeId.ToString() });

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var features = TestDataPayload
            .Array(config, "features")
            .Select(Assert.IsType<Dictionary<string, object>>)
            .ToArray();
        Assert.Equal("acacia::opaque", features[0]["id"]);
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
            "type = \"acacia.render3d.shadowfeature\"\natlas_size = 2048\ncascade_count = 2"
        );
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"\nenabled = false\ncontrast = 0.9");
        var s = WithFeatures(new AcaciaRenderer3DAsset(), new[] { tonemapId.ToString(), shadowId.ToString() });

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var shadow = TestDataPayload.Table(TestDataPayload.Feature(config, "acacia::shadow"), "settings");
        var tonemap = TestDataPayload.Table(TestDataPayload.Feature(config, "acacia::tonemap"), "settings");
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
            "type = \"acacia.render3d.shadowfeature\"\natlas_size = 4096\ncascade_count = 3\nmax_distance = 250.0\n"
                + "depth_bias = 0.01\nslope_bias = 0.02\nnormal_bias = 0.03\nfilter = 2\ncascade_split_lambda = 0.75\n"
                + "quality = 2"
        );
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"\ncontrast = 1.2");
        var s = WithFeatures(new AcaciaRenderer3DAsset(), new[] { shadowId.ToString(), tonemapId.ToString() });

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var shadow = TestDataPayload.Table(TestDataPayload.Feature(config, "acacia::shadow"), "settings");
        var tonemap = TestDataPayload.Table(TestDataPayload.Feature(config, "acacia::tonemap"), "settings");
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
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"\ncontrast = 0.9");
        var s = WithFeatures(new AcaciaRenderer3DAsset(), new[] { tonemapId.ToString() });

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var tonemap = TestDataPayload.Table(TestDataPayload.Feature(config, "acacia::tonemap"), "settings");

        Assert.Equal(new[] { "contrast" }, tonemap.Keys.Order(StringComparer.Ordinal).ToArray());

        foreach (
            byte[] payload in new[]
            {
                AcaciaRenderer3DAsset.CreateForwardDefaultConfigPayload(),
                AcaciaRenderer3DAsset.CreateForwardPlusDefaultConfigPayload(),
                AcaciaRenderer3DAsset.CreateDeferredDefaultConfigPayload(),
            }
        )
        {
            var defaults = TestDataPayload.Table(
                TestDataPayload.Feature(TestDataPayload.DecodeTable(payload), "acacia::tonemap"),
                "settings"
            );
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
            "type = \"acacia.post.bloomfeature\"\n"
                + "threshold = 1.25\nintensity = 0.9\nscatter = 0.35\nmax_iterations = 5"
        );
        var s = WithFeatures(new AcaciaRenderer3DAsset(), new[] { bloomId.ToString() });

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(TestDataPayload.Feature(config, "acacia::bloom"), "settings");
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
        LoadDataAsset(skyboxId.ToString(), "type = \"acacia.render3d.skyfeature\"");
        var s = WithFeatures(new AcaciaRenderer3DAsset(), new[] { skyboxId.ToString() });

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(TestDataPayload.Feature(config, "acacia::sky"), "settings");
        Assert.Equal(32L, settings["aerial_slices"]);
        Assert.Equal(0L, settings["environment_update"]);
        Assert.Equal(0L, settings["clouds_quality"]);
        foreach (
            var key in new[]
            {
                "face_px",
                "face_nx",
                "face_py",
                "face_ny",
                "face_pz",
                "face_nz",
                "intensity",
                "luminance",
                "rotation",
            }
        )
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
            "type = \"acacia.render3d.indirectdrawfeature\"\nmax_draws = 512\ncompact_draws = true"
        );
        LoadDataAsset(opaqueId.ToString(), "type = \"acacia.render3d.opaquefeature\"");
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"acacia.post.compositefeature\"");
        var s = WithFeatures(
            new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Forward },
            new[] { indirectId.ToString(), opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString() }
        );

        var diagnostics = s.Validate();
        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());

        Assert.Empty(diagnostics);
        var settings = TestDataPayload.Table(TestDataPayload.Feature(config, "acacia::indirect_draw"), "settings");
        Assert.Equal(512L, settings["max_draws"]);
        Assert.Equal(true, settings["compact_draws"]);
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_LoadProjectCameraRenderer_ThrowsWhenUnset()
    {
        DataBridge.ClearCache();

        Assert.Throws<InvalidOperationException>(() =>
            AcaciaRenderPipelineAsset.LoadProjectCameraRenderer(CameraSourceKind.Camera3D)
        );
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_LoadProjectCameraRenderer_LoadsConfiguredRenderer()
    {
        DataBridge.ClearCache();
        var rendererId = AssetId.New();
        var gbufferId = AssetId.New();
        var tonemapId = AssetId.New();
        LoadDataAsset(gbufferId.ToString(), "type = \"acacia.render3d.gbufferfeature\"");
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"");
        LoadDataAsset(
            rendererId.ToString(),
            $"type = \"acacia.render.renderer3d\"\nfeature_assets = [\"{gbufferId}\", \"{tonemapId}\"]"
        );
        LoadDataAsset(
            "settings://render_pipeline",
            $"type = \"acacia.render.renderpipeline\"\ndefault_camera3d_renderer = \"{rendererId}\""
        );

        var renderer = AcaciaRenderPipelineAsset.LoadProjectCameraRenderer(CameraSourceKind.Camera3D);

        Assert.Equal(rendererId, renderer.Id);
        Assert.Equal(new[] { gbufferId, tonemapId }, renderer.FeatureAssets.Select(asset => asset.Id).ToArray());
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateAcceptsForwardFeatureSet()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(opaqueId.ToString(), "type = \"acacia.render3d.opaquefeature\"");
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"acacia.post.compositefeature\"");
        var s = WithFeatures(
            new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Forward },
            new[] { opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString() }
        );

        Assert.Empty(s.Validate());
    }

    [Fact]
    public void AcaciaRenderer2DAsset_ValidateAccepts2DFeatureSet()
    {
        DataBridge.ClearCache();
        var spritesId = AssetId.New();
        var overlayId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(spritesId.ToString(), "type = \"acacia.render2d.spritesfeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"acacia.post.compositefeature\"");
        LoadDataAsset(overlayId.ToString(), "type = \"acacia.uipaint.uioverlayfeature\"");
        var s = WithFeatures(
            new AcaciaRenderer2DAsset(),
            new[] { spritesId.ToString(), compositeId.ToString(), overlayId.ToString() }
        );

        Assert.Empty(s.Validate());
    }
}

internal sealed partial class DuplicateSettingsA : AcaciaDataAsset;

internal sealed partial class DuplicateSettingsB : AcaciaDataAsset;

internal sealed partial class RoguePlayerSettings : AcaciaDataAsset;
