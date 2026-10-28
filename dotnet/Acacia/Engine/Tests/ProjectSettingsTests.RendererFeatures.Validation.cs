using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void AcaciaRendererAsset3D_ValidateAcceptsDeferredFeatureSet()
    {
        DataBridge.ClearCache();
        var gbufferId = AssetId.New();
        var lightingId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            gbufferId.ToString(),
            "type = \"AcaciaGBufferFeature\"");
        LoadDataAsset(
            lightingId.ToString(),
            "type = \"AcaciaDeferredLightingFeature\"\norder = 1");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\norder = 2");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\norder = 3");
        var s = new AcaciaRendererAsset3D
        {
            rendering_path = AcaciaRendererPath.Deferred,
            feature_assets = new[] { gbufferId.ToString(), lightingId.ToString(), tonemapId.ToString(), compositeId.ToString() },
        };

        var diagnostics = s.Validate();

        Assert.Empty(diagnostics);
        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        _ = TestDataPayload.Feature(config, "acacia::gbuffer");
        _ = TestDataPayload.Feature(config, "acacia::deferred_lighting");
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateRejectsMissingPathFeature()
    {
        DataBridge.ClearCache();
        var tonemapId = AssetId.New();
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { tonemapId.ToString() },
        };

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d => d.Code == "ACRP108");
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateRejectsBrokenFeatureOrder()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"\norder = 2");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\norder = 1");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\norder = 3");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString() },
        };

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d => d.Code == "ACRP109" && d.Message.Contains("acacia::opaque_unlit", StringComparison.Ordinal));
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateEnforcesAdvancedDeferredOrder()
    {
        DataBridge.ClearCache();
        var gbufferId = AssetId.New();
        var depthCopyId = AssetId.New();
        var decalId = AssetId.New();
        var ssaoId = AssetId.New();
        var deferredId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(gbufferId.ToString(), "type = \"AcaciaGBufferFeature\"");
        LoadDataAsset(depthCopyId.ToString(), "type = \"AcaciaDepthCopyFeature\"");
        LoadDataAsset(decalId.ToString(), "type = \"AcaciaDecalFeature\"");
        LoadDataAsset(ssaoId.ToString(), "type = \"AcaciaSsaoFeature\"");
        LoadDataAsset(deferredId.ToString(), "type = \"AcaciaDeferredLightingFeature\"");
        LoadDataAsset(tonemapId.ToString(), "type = \"AcaciaTonemapFeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"AcaciaCompositeFeature\"");

        var valid = new AcaciaRendererAsset3D
        {
            RenderingPath = AcaciaRendererPath.Deferred,
            feature_assets = new[]
            {
                gbufferId.ToString(), depthCopyId.ToString(), decalId.ToString(),
                ssaoId.ToString(), deferredId.ToString(), tonemapId.ToString(),
                compositeId.ToString(),
            },
        };
        Assert.DoesNotContain(valid.Validate(), diagnostic => diagnostic.Code == "ACRP109");

        var invalid = new AcaciaRendererAsset3D
        {
            RenderingPath = AcaciaRendererPath.Deferred,
            feature_assets = new[]
            {
                gbufferId.ToString(), depthCopyId.ToString(), deferredId.ToString(),
                ssaoId.ToString(), decalId.ToString(), tonemapId.ToString(),
                compositeId.ToString(),
            },
        };
        var diagnostics = invalid.Validate();

        Assert.Contains(diagnostics, diagnostic =>
            diagnostic.Code == "ACRP109"
            && diagnostic.Message.Contains("acacia::decals", StringComparison.Ordinal)
            && diagnostic.Message.Contains("acacia::ssao", StringComparison.Ordinal));
        Assert.Contains(diagnostics, diagnostic =>
            diagnostic.Code == "ACRP109"
            && diagnostic.Message.Contains("acacia::ssao", StringComparison.Ordinal)
            && diagnostic.Message.Contains("acacia::deferred_lighting", StringComparison.Ordinal));
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateRejectsDuplicateAndInvalidEntries()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"\norder = -1");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { opaqueId.ToString(), opaqueId.ToString(), "" },
        };

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d => d.Code == "ACRP101");
        Assert.Contains(diagnostics, d => d.Code == "ACRP102");
        Assert.Contains(diagnostics, d => d.Code == "ACRP104");
        Assert.Contains(diagnostics, d => d.Code == "ACRP107");
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_ValidateRejectsInvalidMsaaSampleCount()
    {
        var s = new AcaciaRenderPipelineAsset
        {
            sample_count = 3,
        };

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d => d.Code == "ACRP100" && d.Message.Contains("sample_count", StringComparison.Ordinal));
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_ValidateRejectsInvalidRenderScaleWithoutDefaultRenderer()
    {
        var s = new AcaciaRenderPipelineAsset
        {
            render_scale = 0.0f,
        };

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d => d.Code == "ACRP100" && d.Message.Contains("render_scale", StringComparison.Ordinal));
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateRejectsInvalidFeatureSettings()
    {
        DataBridge.ClearCache();
        var shadowId = AssetId.New();
        LoadDataAsset(
            shadowId.ToString(),
            "type = \"AcaciaShadowFeature\"\ncascade_count = 9\nmax_distance = -1");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { shadowId.ToString() },
        };

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains("cascade_count", StringComparison.Ordinal));
        Assert.Contains(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains("max_distance", StringComparison.Ordinal));
    }

    [Fact]
    public void AcaciaRendererFeatureAssets_ExposeBuiltInFeatureIds()
    {
        AcaciaRendererFeatureAsset[] features =
        {
            new AcaciaShadowFeature(),
            new AcaciaOpaqueFeature(),
            new AcaciaTransparentFeature(),
            new AcaciaLightClustersFeature(),
            new AcaciaGBufferFeature(),
            new AcaciaDepthCopyFeature(),
            new AcaciaDecalFeature(),
            new AcaciaSsaoFeature(),
            new AcaciaVolumetricFeature(),
            new AcaciaContactShadowFeature(),
            new AcaciaDeferredLightingFeature(),
            new AcaciaSubsurfaceFeature(),
            new AcaciaSkyFeature(),
            new AcaciaHizFeature(),
            new AcaciaSsrFeature(),
            new AcaciaDepthOfFieldFeature(),
            new AcaciaMotionBlurFeature(),
            new AcaciaTemporalAntiAliasingFeature(),
            new AcaciaBloomFeature(),
            new AcaciaColorGradingFeature(),
            new AcaciaAntiAliasingFeature(),
            new AcaciaTonemapFeature(),
            new AcaciaSpritesFeature(),
            new AcaciaWorldSpritesFeature(),
            new AcaciaUiOverlayFeature(),
            new AcaciaUiScreenCameraFeature(),
            new AcaciaUiWorldSpaceFeature(),
            new AcaciaCompositeFeature(),
            new AcaciaGpuCullFeature(),
            new AcaciaIndirectDrawFeature(),
            new AcaciaSkinnedMeshFeature(),
        };

        var ids = features.Select(f => f.FeatureId).ToArray();

        Assert.Equal(
            new[]
            {
                AcaciaRenderFeatureIds.ShadowCsm,
                AcaciaRenderFeatureIds.OpaqueUnlit,
                AcaciaRenderFeatureIds.Transparent,
                AcaciaRenderFeatureIds.LightClusters,
                AcaciaRenderFeatureIds.GBuffer,
                AcaciaRenderFeatureIds.DepthCopy,
                AcaciaRenderFeatureIds.Decals,
                AcaciaRenderFeatureIds.Ssao,
                AcaciaRenderFeatureIds.Volumetric,
                AcaciaRenderFeatureIds.ContactShadows,
                AcaciaRenderFeatureIds.DeferredLighting,
                AcaciaRenderFeatureIds.Subsurface,
                AcaciaRenderFeatureIds.Sky,
                AcaciaRenderFeatureIds.HizBuild,
                AcaciaRenderFeatureIds.Ssr,
                AcaciaRenderFeatureIds.DepthOfField,
                AcaciaRenderFeatureIds.MotionBlur,
                AcaciaRenderFeatureIds.TemporalAntiAliasing,
                AcaciaRenderFeatureIds.Bloom,
                AcaciaRenderFeatureIds.ColorGrading,
                AcaciaRenderFeatureIds.AntiAliasing,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Sprites,
                AcaciaRenderFeatureIds.WorldSprites,
                AcaciaRenderFeatureIds.UiOverlay,
                AcaciaRenderFeatureIds.UiScreenCamera,
                AcaciaRenderFeatureIds.UiWorldSpace,
                AcaciaRenderFeatureIds.Composite,
                AcaciaRenderFeatureIds.GpuCull,
                AcaciaRenderFeatureIds.IndirectDraw,
                AcaciaRenderFeatureIds.SkinnedMeshes,
            },
            ids);

        Assert.True(new AcaciaShadowFeature().IsNativeBacked);
        Assert.True(new AcaciaLightClustersFeature().IsNativeBacked);
        Assert.True(new AcaciaOpaqueFeature().IsNativeBacked);
        Assert.True(new AcaciaTransparentFeature().IsNativeBacked);
        Assert.True(new AcaciaGBufferFeature().IsNativeBacked);
        Assert.True(new AcaciaDepthCopyFeature().IsNativeBacked);
        Assert.True(new AcaciaDecalFeature().IsNativeBacked);
        Assert.True(new AcaciaSsaoFeature().IsNativeBacked);
        Assert.True(new AcaciaVolumetricFeature().IsNativeBacked);
        Assert.True(new AcaciaContactShadowFeature().IsNativeBacked);
        Assert.True(new AcaciaDeferredLightingFeature().IsNativeBacked);
        Assert.True(new AcaciaSubsurfaceFeature().IsNativeBacked);
        Assert.True(new AcaciaSkyFeature().IsNativeBacked);
        Assert.True(new AcaciaDepthOfFieldFeature().IsNativeBacked);
        Assert.True(new AcaciaMotionBlurFeature().IsNativeBacked);
        Assert.True(new AcaciaTemporalAntiAliasingFeature().IsNativeBacked);
        Assert.True(new AcaciaBloomFeature().IsNativeBacked);
        Assert.True(new AcaciaColorGradingFeature().IsNativeBacked);
        Assert.True(new AcaciaAntiAliasingFeature().IsNativeBacked);
        Assert.True(new AcaciaTonemapFeature().IsNativeBacked);
        Assert.True(new AcaciaSpritesFeature().IsNativeBacked);
        Assert.True(new AcaciaWorldSpritesFeature().IsNativeBacked);
        Assert.True(new AcaciaUiOverlayFeature().IsNativeBacked);
        Assert.True(new AcaciaUiScreenCameraFeature().IsNativeBacked);
        Assert.True(new AcaciaUiWorldSpaceFeature().IsNativeBacked);
        Assert.True(new AcaciaCompositeFeature().IsNativeBacked);
        Assert.False(new AcaciaGpuCullFeature().IsNativeBacked);
        Assert.True(new AcaciaIndirectDrawFeature().IsNativeBacked);
        Assert.False(new AcaciaSkinnedMeshFeature().IsNativeBacked);
        Assert.False(new AcaciaSkinnedMeshFeature().Enabled);
    }

    [Fact]
    public void NativeBackedFeatureClasses_MatchCanonicalCatalog()
    {
        // Reflection guard paired with the Rust catalog test
        // `catalog_matches_canonical_native_backed_set`
        // (crates/acacia-render/src/config/catalog.rs). Every concrete feature
        // class the engine ships whose id the native pipeline backs must appear
        // in this canonical set -- the same set the build-time renderer compiler
        // resolves. Reflecting the classes (rather than listing them by hand)
        // also catches a newly added native-backed feature that forgets to
        // register on either side: whichever list drifts fails its test.
        var featureBase = typeof(AcaciaRendererFeatureAsset);
        var nativeBackedIds = featureBase.Assembly.GetTypes()
            .Where(type => type.IsClass && !type.IsAbstract && featureBase.IsAssignableFrom(type))
            .Select(type => (AcaciaRendererFeatureAsset)Activator.CreateInstance(type, nonPublic: true)!)
            .Where(feature => feature.IsNativeBacked)
            .Select(feature => feature.FeatureId.Value)
            .OrderBy(value => value, StringComparer.Ordinal)
            .ToArray();

        var expected = new[]
        {
            AcaciaRenderFeatureIdValues.ShadowCsm,
            AcaciaRenderFeatureIdValues.LightClusters,
            AcaciaRenderFeatureIdValues.OpaqueUnlit,
            AcaciaRenderFeatureIdValues.Transparent,
            AcaciaRenderFeatureIdValues.GBuffer,
            AcaciaRenderFeatureIdValues.DepthCopy,
            AcaciaRenderFeatureIdValues.Decals,
            AcaciaRenderFeatureIdValues.Ssao,
            AcaciaRenderFeatureIdValues.ContactShadows,
            AcaciaRenderFeatureIdValues.DeferredLighting,
            AcaciaRenderFeatureIdValues.Subsurface,
            AcaciaRenderFeatureIdValues.Sky,
            AcaciaRenderFeatureIdValues.DepthOfField,
            AcaciaRenderFeatureIdValues.MotionBlur,
            AcaciaRenderFeatureIdValues.TemporalAntiAliasing,
            AcaciaRenderFeatureIdValues.Volumetric,
            AcaciaRenderFeatureIdValues.Bloom,
            AcaciaRenderFeatureIdValues.ColorGrading,
            AcaciaRenderFeatureIdValues.AntiAliasing,
            AcaciaRenderFeatureIdValues.Tonemap,
            AcaciaRenderFeatureIdValues.Sprites,
            AcaciaRenderFeatureIdValues.WorldSprites,
            AcaciaRenderFeatureIdValues.UiOverlay,
            AcaciaRenderFeatureIdValues.UiScreenCamera,
            AcaciaRenderFeatureIdValues.UiWorldSpace,
            AcaciaRenderFeatureIdValues.Composite,
            AcaciaRenderFeatureIdValues.IndirectDraw,
        }.OrderBy(value => value, StringComparer.Ordinal).ToArray();

        Assert.Equal(expected, nativeBackedIds);
    }

    [Fact]
    public void AcaciaDepthOfFieldFeature_ValidatesItsBlurAndItsPlaceAfterTheScene()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var transparentId = AssetId.New();
        var depthOfFieldId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(opaqueId.ToString(), "type = \"AcaciaOpaqueFeature\"");
        LoadDataAsset(transparentId.ToString(), "type = \"AcaciaTransparentFeature\"");
        LoadDataAsset(depthOfFieldId.ToString(), "type = \"AcaciaDepthOfFieldFeature\"\nmax_blur_radius = 0.05");
        LoadDataAsset(tonemapId.ToString(), "type = \"AcaciaTonemapFeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"AcaciaCompositeFeature\"");

        var valid = new AcaciaRendererAsset3D
        {
            rendering_path = AcaciaRendererPath.Forward,
            feature_assets = new[]
            {
                opaqueId.ToString(), transparentId.ToString(), depthOfFieldId.ToString(),
                tonemapId.ToString(), compositeId.ToString(),
            },
        };
        Assert.Empty(valid.Validate());
        var config = TestDataPayload.DecodeTable(valid.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::depth_of_field"),
            "settings");
        Assert.Equal(0.05, Assert.IsType<double>(settings["max_blur_radius"]), 5);

        var blurredAfterTonemap = new AcaciaRendererAsset3D
        {
            rendering_path = AcaciaRendererPath.Forward,
            feature_assets = new[]
            {
                opaqueId.ToString(), transparentId.ToString(), tonemapId.ToString(),
                depthOfFieldId.ToString(), compositeId.ToString(),
            },
        };
        Assert.Contains(blurredAfterTonemap.Validate(), diagnostic =>
            diagnostic.Code == "ACRP109"
            && diagnostic.Message.Contains("'acacia::depth_of_field' must be ordered before 'acacia::tonemap'", StringComparison.Ordinal));

        var tooWide = new AcaciaDepthOfFieldFeature { MaxBlurRadius = 0.2f };
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        tooWide.ValidateSettings(depthOfFieldId.ToString(), diagnostics);
        Assert.Contains(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains("max_blur_radius", StringComparison.Ordinal));
        Assert.Equal(0.015f, new AcaciaDepthOfFieldFeature().MaxBlurRadius);
    }

    [Fact]
    public void AcaciaTemporalAntiAliasingFeature_ValidatesItsSettingsAndItsPlaceBeforeThePostEffects()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var transparentId = AssetId.New();
        var temporalId = AssetId.New();
        var bloomId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(opaqueId.ToString(), "type = \"AcaciaOpaqueFeature\"");
        LoadDataAsset(transparentId.ToString(), "type = \"AcaciaTransparentFeature\"");
        LoadDataAsset(
            temporalId.ToString(),
            "type = \"AcaciaTemporalAntiAliasingFeature\"\nquality = 2\nsharpness = 0.25\ncurrent_frame_weight = 0.05\nanti_flicker = 0.75");
        LoadDataAsset(bloomId.ToString(), "type = \"AcaciaBloomFeature\"");
        LoadDataAsset(tonemapId.ToString(), "type = \"AcaciaTonemapFeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"AcaciaCompositeFeature\"");

        var valid = new AcaciaRendererAsset3D
        {
            rendering_path = AcaciaRendererPath.Forward,
            feature_assets = new[]
            {
                opaqueId.ToString(), transparentId.ToString(), temporalId.ToString(),
                bloomId.ToString(), tonemapId.ToString(), compositeId.ToString(),
            },
        };
        Assert.Empty(valid.Validate());
        var config = TestDataPayload.DecodeTable(valid.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::temporal_aa"),
            "settings");
        Assert.Equal(2L, Convert.ToInt64(settings["quality"]));
        Assert.Equal(0.25, Assert.IsType<double>(settings["sharpness"]), 5);
        Assert.Equal(0.05, Assert.IsType<double>(settings["current_frame_weight"]), 5);
        Assert.Equal(0.75, Assert.IsType<double>(settings["anti_flicker"]), 5);

        var resolvedAfterBloom = new AcaciaRendererAsset3D
        {
            rendering_path = AcaciaRendererPath.Forward,
            feature_assets = new[]
            {
                opaqueId.ToString(), transparentId.ToString(), bloomId.ToString(),
                temporalId.ToString(), tonemapId.ToString(), compositeId.ToString(),
            },
        };
        Assert.Contains(resolvedAfterBloom.Validate(), diagnostic =>
            diagnostic.Code == "ACRP109"
            && diagnostic.Message.Contains("'acacia::temporal_aa' must be ordered before 'acacia::bloom'", StringComparison.Ordinal));

        var resolvedBeforeTransparent = new AcaciaRendererAsset3D
        {
            rendering_path = AcaciaRendererPath.Forward,
            feature_assets = new[]
            {
                opaqueId.ToString(), temporalId.ToString(), transparentId.ToString(),
                tonemapId.ToString(), compositeId.ToString(),
            },
        };
        Assert.Contains(resolvedBeforeTransparent.Validate(), diagnostic =>
            diagnostic.Code == "ACRP109"
            && diagnostic.Message.Contains("'acacia::transparent' must be ordered before 'acacia::temporal_aa'", StringComparison.Ordinal));

        var outOfRange = new AcaciaTemporalAntiAliasingFeature
        {
            Sharpness = 1.5f,
            CurrentFrameWeight = 0.0f,
            AntiFlicker = float.NaN,
        };
        outOfRange.quality = (AcaciaTemporalAntiAliasingQuality)3;
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        outOfRange.ValidateSettings(temporalId.ToString(), diagnostics);
        foreach (var field in new[] { "quality", "sharpness", "current_frame_weight", "anti_flicker" })
            Assert.Contains(diagnostics, d => d.Code == "ACRP120" && d.Message.Contains(field, StringComparison.Ordinal));

        var defaults = new AcaciaTemporalAntiAliasingFeature();
        Assert.Equal(AcaciaTemporalAntiAliasingQuality.Medium, defaults.Quality);
        Assert.Equal(0.0f, defaults.Sharpness);
        Assert.Equal(0.1f, defaults.CurrentFrameWeight);
        Assert.Equal(0.5f, defaults.AntiFlicker);
    }

    [Fact]
    public void AcaciaRendererFeatureAsset_LoadsInheritedFields()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();

        LoadDataAsset(
            id.ToString(),
            "type = \"AcaciaSsaoFeature\"\nenabled = false\norder = 4\nradius = 1.25\nsample_count = 16");

        using var handle = Assets.Load(AssetRef<AcaciaSsaoFeature>.From(id));

        Assert.True(handle.IsLoaded);
        Assert.False(handle.Asset.enabled);
        Assert.Equal(4, handle.Asset.order);
        Assert.Equal(1.25f, handle.Asset.radius, 5);
        Assert.Equal(16, handle.Asset.sample_count);
    }

    [Fact]
    public void ContactShadows_LoadSettingsAndRejectInvalidRays()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        LoadDataAsset(id.ToString(), "type = \"AcaciaContactShadowFeature\"\nlength = 2.0\nmax_distance = 30.0\nsteps = 24\nthickness = 0.3\nhalf_resolution = false");
        using var handle = Assets.Load(AssetRef<AcaciaContactShadowFeature>.From(id));
        Assert.True(handle.IsLoaded);
        var feature = handle.Asset;
        Assert.Equal(2.0f, feature.Length);
        Assert.Equal(30.0f, feature.MaxDistance);
        Assert.Equal(24, feature.Steps);
        Assert.Equal(0.3f, feature.Thickness);
        Assert.False(feature.HalfResolution);
        Assert.Equal(5, feature.GetSettings().Count);
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        feature.ValidateSettings(id.ToString(), diagnostics);
        Assert.Empty(diagnostics);
        feature.Length = float.NaN;
        feature.MaxDistance = -1;
        feature.Steps = 65;
        feature.Thickness = float.PositiveInfinity;
        feature.ValidateSettings(id.ToString(), diagnostics);
        Assert.Equal(4, diagnostics.Count);
    }

    private static void LoadDataAsset(string id, string toml)
    {
        var assetId = id.StartsWith("settings://", StringComparison.Ordinal)
            ? AssetId.FromStableName(id)
            : AssetId.Parse(id);
        Assert.Equal(0, DataBridge.CacheDataAsset(assetId, TestDataPayload.Encode(toml)));
    }
    [Fact]
    public void MotionBlur_AuthorsItsAmountAndRejectsInvalidSettings()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var blurId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(opaqueId.ToString(), "type = \"AcaciaOpaqueFeature\"");
        LoadDataAsset(blurId.ToString(), "type = \"AcaciaMotionBlurFeature\"\namount = 0.75\nmax_blur_radius = 0.04\nsample_count = 24");
        LoadDataAsset(tonemapId.ToString(), "type = \"AcaciaTonemapFeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"AcaciaCompositeFeature\"");
        var renderer = new AcaciaRendererAsset3D
        {
            rendering_path = AcaciaRendererPath.Forward,
            feature_assets = new[] { opaqueId.ToString(), blurId.ToString(), tonemapId.ToString(), compositeId.ToString() },
        };
        Assert.Empty(renderer.Validate());
        var config = TestDataPayload.DecodeTable(renderer.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(TestDataPayload.Feature(config, "acacia::motion_blur"), "settings");
        Assert.Equal(0.75, Assert.IsType<double>(settings["amount"]), 5);
        Assert.Equal(0.04, Assert.IsType<double>(settings["max_blur_radius"]), 5);
        Assert.Equal(24L, Assert.IsType<long>(settings["sample_count"]));
        var invalid = new AcaciaMotionBlurFeature { Amount = -0.1f, MaxBlurRadius = 0.2f, SampleCount = 2 };
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        invalid.ValidateSettings(blurId.ToString(), diagnostics);
        Assert.Equal(3, diagnostics.Count);
        Assert.All(diagnostics, diagnostic => Assert.Equal("ACRP120", diagnostic.Code));
    }

}
