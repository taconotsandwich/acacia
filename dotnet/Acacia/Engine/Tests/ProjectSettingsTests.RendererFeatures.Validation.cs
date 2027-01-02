using Acacia.Engine.CompilerServices;
using Acacia.Engine.Post;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void AcaciaRenderer3DAsset_ValidateAcceptsDeferredFeatureSet()
    {
        DataBridge.ClearCache();
        var gbufferId = AssetId.New();
        var lightingId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(gbufferId.ToString(), "type = \"acacia.render3d.gbufferfeature\"");
        LoadDataAsset(lightingId.ToString(), "type = \"acacia.render3d.deferredlightingfeature\"");
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"acacia.post.compositefeature\"");
        var s = WithFeatures(
            new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Deferred },
            new[] { gbufferId.ToString(), lightingId.ToString(), tonemapId.ToString(), compositeId.ToString() }
        );

        var diagnostics = s.Validate();

        Assert.Empty(diagnostics);
        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        _ = TestDataPayload.Feature(config, "acacia::gbuffer");
        _ = TestDataPayload.Feature(config, "acacia::deferred_lighting");
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateRejectsMissingPathFeature()
    {
        DataBridge.ClearCache();
        var tonemapId = AssetId.New();
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"");
        var s = WithFeatures(new AcaciaRenderer3DAsset(), new[] { tonemapId.ToString() });

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d => d.Code == "ACRP108");
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateRejectsBrokenFeatureOrder()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(opaqueId.ToString(), "type = \"acacia.render3d.opaquefeature\"");
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"acacia.post.compositefeature\"");
        var s = WithFeatures(
            new AcaciaRenderer3DAsset(),
            new[] { tonemapId.ToString(), opaqueId.ToString(), compositeId.ToString() }
        );

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d =>
            d.Code == "ACRP109" && d.Message.Contains("acacia::opaque", StringComparison.Ordinal)
        );
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateEnforcesAdvancedDeferredOrder()
    {
        DataBridge.ClearCache();
        var gbufferId = AssetId.New();
        var depthCopyId = AssetId.New();
        var decalId = AssetId.New();
        var ssaoId = AssetId.New();
        var deferredId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(gbufferId.ToString(), "type = \"acacia.render3d.gbufferfeature\"");
        LoadDataAsset(depthCopyId.ToString(), "type = \"acacia.render3d.depthcopyfeature\"");
        LoadDataAsset(decalId.ToString(), "type = \"acacia.render3d.decalfeature\"");
        LoadDataAsset(ssaoId.ToString(), "type = \"acacia.render3d.ssaofeature\"");
        LoadDataAsset(deferredId.ToString(), "type = \"acacia.render3d.deferredlightingfeature\"");
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"acacia.post.compositefeature\"");

        var valid = WithFeatures(
            new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Deferred },
            new[]
            {
                gbufferId.ToString(),
                depthCopyId.ToString(),
                decalId.ToString(),
                ssaoId.ToString(),
                deferredId.ToString(),
                tonemapId.ToString(),
                compositeId.ToString(),
            }
        );
        Assert.DoesNotContain(valid.Validate(), diagnostic => diagnostic.Code == "ACRP109");

        var invalid = WithFeatures(
            new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Deferred },
            new[]
            {
                gbufferId.ToString(),
                depthCopyId.ToString(),
                deferredId.ToString(),
                ssaoId.ToString(),
                decalId.ToString(),
                tonemapId.ToString(),
                compositeId.ToString(),
            }
        );
        var diagnostics = invalid.Validate();

        Assert.Contains(diagnostics, diagnostic =>
            diagnostic.Code == "ACRP109"
            && diagnostic.Message.Contains("acacia::decal", StringComparison.Ordinal)
            && diagnostic.Message.Contains("acacia::ssao", StringComparison.Ordinal)
        );
        Assert.Contains(diagnostics, diagnostic =>
            diagnostic.Code == "ACRP109"
            && diagnostic.Message.Contains("acacia::ssao", StringComparison.Ordinal)
            && diagnostic.Message.Contains("acacia::deferred_lighting", StringComparison.Ordinal)
        );
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateRejectsDuplicateAndInvalidEntries()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        LoadDataAsset(opaqueId.ToString(), "type = \"acacia.render3d.opaquefeature\"");
        var s = WithFeatures(new AcaciaRenderer3DAsset(), new[] { opaqueId.ToString(), opaqueId.ToString(), "" });

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d => d.Code == "ACRP101");
        Assert.Contains(diagnostics, d => d.Code == "ACRP102");
        Assert.Contains(diagnostics, d => d.Code == "ACRP107");
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_ValidateRejectsInvalidMsaaSampleCount()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        LoadDataAsset(id.ToString(), "type = \"acacia.render.renderpipeline\"\nsample_count = 3");
        using var handle = Assets.Load(AssetRef<AcaciaRenderPipelineAsset>.From(id));

        var diagnostics = handle.Asset.Validate();

        Assert.Contains(diagnostics, d =>
            d.Code == "ACRP100" && d.Message.Contains("sample_count", StringComparison.Ordinal)
        );
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_ValidateRejectsInvalidRenderScaleWithoutDefaultRenderer()
    {
        var s = new AcaciaRenderPipelineAsset { RenderScale = 0.0f };

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d =>
            d.Code == "ACRP100" && d.Message.Contains("render_scale", StringComparison.Ordinal)
        );
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateRejectsInvalidFeatureSettings()
    {
        DataBridge.ClearCache();
        var shadowId = AssetId.New();
        LoadDataAsset(
            shadowId.ToString(),
            "type = \"acacia.render3d.shadowfeature\"\ncascade_count = 9\nmax_distance = -1"
        );
        var s = WithFeatures(new AcaciaRenderer3DAsset(), new[] { shadowId.ToString() });

        var diagnostics = s.Validate();

        Assert.Contains(diagnostics, d =>
            d.Code == "ACRP120" && d.Message.Contains("cascade_count", StringComparison.Ordinal)
        );
        Assert.Contains(diagnostics, d =>
            d.Code == "ACRP120" && d.Message.Contains("max_distance", StringComparison.Ordinal)
        );
    }

    [Fact]
    public void AcaciaRenderFeatureAssets_ExposeBuiltInFeatureIds()
    {
        AcaciaRenderFeatureAsset[] features =
        {
            new AcaciaShadowFeatureAsset(),
            new AcaciaOpaqueFeatureAsset(),
            new AcaciaTransparentFeatureAsset(),
            new AcaciaLightClustersFeatureAsset(),
            new AcaciaGBufferFeatureAsset(),
            new AcaciaDepthCopyFeatureAsset(),
            new AcaciaDecalFeatureAsset(),
            new AcaciaSsaoFeatureAsset(),
            new AcaciaVolumetricFeatureAsset(),
            new AcaciaContactShadowFeatureAsset(),
            new AcaciaDeferredLightingFeatureAsset(),
            new AcaciaSubsurfaceFeatureAsset(),
            new AcaciaSkyFeatureAsset(),
            new AcaciaHiZBuildFeatureAsset(),
            new AcaciaSsrFeatureAsset(),
            new AcaciaDepthOfFieldFeatureAsset(),
            new AcaciaMotionBlurFeatureAsset(),
            new AcaciaTemporalAntiAliasingFeatureAsset(),
            new AcaciaBloomFeatureAsset(),
            new AcaciaColorGradingFeatureAsset(),
            new AcaciaAntiAliasingFeatureAsset(),
            new AcaciaTonemapFeatureAsset(),
            new AcaciaSpritesFeatureAsset(),
            new AcaciaWorldSpritesFeatureAsset(),
            new AcaciaUIOverlayFeatureAsset(),
            new AcaciaUIScreenCameraFeatureAsset(),
            new AcaciaUIWorldSpaceFeatureAsset(),
            new AcaciaCompositeFeatureAsset(),
            new AcaciaGpuCullFeatureAsset(),
            new AcaciaIndirectDrawFeatureAsset(),
            new AcaciaSkinnedMeshDeformFeatureAsset(),
        };

        var ids = features.Select(f => f.FeatureId).ToArray();

        Assert.Equal(
            new[]
            {
                AcaciaRenderFeatureIds.Shadow,
                AcaciaRenderFeatureIds.Opaque,
                AcaciaRenderFeatureIds.Transparent,
                AcaciaRenderFeatureIds.LightClusters,
                AcaciaRenderFeatureIds.GBuffer,
                AcaciaRenderFeatureIds.DepthCopy,
                AcaciaRenderFeatureIds.Decal,
                AcaciaRenderFeatureIds.Ssao,
                AcaciaRenderFeatureIds.Volumetric,
                AcaciaRenderFeatureIds.ContactShadow,
                AcaciaRenderFeatureIds.DeferredLighting,
                AcaciaRenderFeatureIds.Subsurface,
                AcaciaRenderFeatureIds.Sky,
                AcaciaRenderFeatureIds.HiZBuild,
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
                AcaciaRenderFeatureIds.UIOverlay,
                AcaciaRenderFeatureIds.UIScreenCamera,
                AcaciaRenderFeatureIds.UIWorldSpace,
                AcaciaRenderFeatureIds.Composite,
                AcaciaRenderFeatureIds.GpuCull,
                AcaciaRenderFeatureIds.IndirectDraw,
                AcaciaRenderFeatureIds.SkinnedMeshDeform,
            },
            ids
        );

        Assert.True(new AcaciaShadowFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaLightClustersFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaOpaqueFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaTransparentFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaGBufferFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaDepthCopyFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaDecalFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaSsaoFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaVolumetricFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaContactShadowFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaDeferredLightingFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaSubsurfaceFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaSkyFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaDepthOfFieldFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaMotionBlurFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaTemporalAntiAliasingFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaBloomFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaColorGradingFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaAntiAliasingFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaTonemapFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaSpritesFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaWorldSpritesFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaUIOverlayFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaUIScreenCameraFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaUIWorldSpaceFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaCompositeFeatureAsset().IsNativeBacked);
        Assert.False(new AcaciaGpuCullFeatureAsset().IsNativeBacked);
        Assert.True(new AcaciaIndirectDrawFeatureAsset().IsNativeBacked);
        Assert.False(new AcaciaSkinnedMeshDeformFeatureAsset().IsNativeBacked);
        Assert.False(new AcaciaSkinnedMeshDeformFeatureAsset().Enabled);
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
        var featureBase = typeof(AcaciaRenderFeatureAsset);
        var nativeBackedIds = featureBase
            .Assembly.GetTypes()
            .Where(type => type.IsClass && !type.IsAbstract && featureBase.IsAssignableFrom(type))
            .Select(type => (AcaciaRenderFeatureAsset)Activator.CreateInstance(type, nonPublic: true)!)
            .Where(feature => feature.IsNativeBacked)
            .Select(feature => feature.FeatureId.Value)
            .OrderBy(value => value, StringComparer.Ordinal)
            .ToArray();

        var expected = new[]
        {
            AcaciaRenderFeatureIdValues.Shadow,
            AcaciaRenderFeatureIdValues.LightClusters,
            AcaciaRenderFeatureIdValues.Opaque,
            AcaciaRenderFeatureIdValues.Transparent,
            AcaciaRenderFeatureIdValues.GBuffer,
            AcaciaRenderFeatureIdValues.DepthCopy,
            AcaciaRenderFeatureIdValues.Decal,
            AcaciaRenderFeatureIdValues.Ssao,
            AcaciaRenderFeatureIdValues.ContactShadow,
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
            AcaciaRenderFeatureIdValues.UIOverlay,
            AcaciaRenderFeatureIdValues.UIScreenCamera,
            AcaciaRenderFeatureIdValues.UIWorldSpace,
            AcaciaRenderFeatureIdValues.Composite,
            AcaciaRenderFeatureIdValues.IndirectDraw,
        }
            .OrderBy(value => value, StringComparer.Ordinal)
            .ToArray();

        Assert.Equal(expected, nativeBackedIds);
    }

    [Fact]
    public void AcaciaDepthOfFieldFeatureAsset_ValidatesItsBlurAndItsPlaceAfterTheScene()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var transparentId = AssetId.New();
        var depthOfFieldId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(opaqueId.ToString(), "type = \"acacia.render3d.opaquefeature\"");
        LoadDataAsset(transparentId.ToString(), "type = \"acacia.render3d.transparentfeature\"");
        LoadDataAsset(
            depthOfFieldId.ToString(),
            "type = \"acacia.render3d.depthoffieldfeature\"\nmax_blur_radius = 0.05"
        );
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"acacia.post.compositefeature\"");

        var valid = WithFeatures(
            new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Forward },
            new[]
            {
                opaqueId.ToString(),
                transparentId.ToString(),
                depthOfFieldId.ToString(),
                tonemapId.ToString(),
                compositeId.ToString(),
            }
        );
        Assert.Empty(valid.Validate());
        var config = TestDataPayload.DecodeTable(valid.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(TestDataPayload.Feature(config, "acacia::depth_of_field"), "settings");
        Assert.Equal(0.05, Assert.IsType<double>(settings["max_blur_radius"]), 5);

        var blurredAfterTonemap = WithFeatures(
            new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Forward },
            new[]
            {
                opaqueId.ToString(),
                transparentId.ToString(),
                tonemapId.ToString(),
                depthOfFieldId.ToString(),
                compositeId.ToString(),
            }
        );
        Assert.Contains(blurredAfterTonemap.Validate(), diagnostic =>
            diagnostic.Code == "ACRP109"
            && diagnostic.Message.Contains(
                "'acacia::depth_of_field' must be ordered before 'acacia::tonemap'",
                StringComparison.Ordinal
            )
        );

        var tooWide = new AcaciaDepthOfFieldFeatureAsset { MaxBlurRadius = 0.2f };
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        tooWide.ValidateSettings(depthOfFieldId.ToString(), diagnostics);
        Assert.Contains(diagnostics, d =>
            d.Code == "ACRP120" && d.Message.Contains("max_blur_radius", StringComparison.Ordinal)
        );
        Assert.Equal(0.015f, new AcaciaDepthOfFieldFeatureAsset().MaxBlurRadius);
    }

    [Fact]
    public void AcaciaTemporalAntiAliasingFeatureAsset_ValidatesItsSettingsAndItsPlaceBeforeThePostEffects()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var transparentId = AssetId.New();
        var temporalId = AssetId.New();
        var bloomId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(opaqueId.ToString(), "type = \"acacia.render3d.opaquefeature\"");
        LoadDataAsset(transparentId.ToString(), "type = \"acacia.render3d.transparentfeature\"");
        LoadDataAsset(
            temporalId.ToString(),
            "type = \"acacia.render3d.temporalantialiasingfeature\"\n"
                + "quality = 2\nsharpness = 0.25\ncurrent_frame_weight = "
                + "0.05\nanti_flicker = 0.75"
        );
        LoadDataAsset(bloomId.ToString(), "type = \"acacia.post.bloomfeature\"");
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"acacia.post.compositefeature\"");

        var valid = WithFeatures(
            new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Forward },
            new[]
            {
                opaqueId.ToString(),
                transparentId.ToString(),
                temporalId.ToString(),
                bloomId.ToString(),
                tonemapId.ToString(),
                compositeId.ToString(),
            }
        );
        Assert.Empty(valid.Validate());
        var config = TestDataPayload.DecodeTable(valid.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(
            TestDataPayload.Feature(config, "acacia::temporal_anti_aliasing"),
            "settings"
        );
        Assert.Equal(2L, Convert.ToInt64(settings["quality"]));
        Assert.Equal(0.25, Assert.IsType<double>(settings["sharpness"]), 5);
        Assert.Equal(0.05, Assert.IsType<double>(settings["current_frame_weight"]), 5);
        Assert.Equal(0.75, Assert.IsType<double>(settings["anti_flicker"]), 5);

        var resolvedAfterBloom = WithFeatures(
            new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Forward },
            new[]
            {
                opaqueId.ToString(),
                transparentId.ToString(),
                bloomId.ToString(),
                temporalId.ToString(),
                tonemapId.ToString(),
                compositeId.ToString(),
            }
        );
        Assert.Contains(resolvedAfterBloom.Validate(), diagnostic =>
            diagnostic.Code == "ACRP109"
            && diagnostic.Message.Contains(
                "'acacia::temporal_anti_aliasing' must be ordered before 'acacia::bloom'",
                StringComparison.Ordinal
            )
        );

        var resolvedBeforeTransparent = WithFeatures(
            new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Forward },
            new[]
            {
                opaqueId.ToString(),
                temporalId.ToString(),
                transparentId.ToString(),
                tonemapId.ToString(),
                compositeId.ToString(),
            }
        );
        Assert.Contains(resolvedBeforeTransparent.Validate(), diagnostic =>
            diagnostic.Code == "ACRP109"
            && diagnostic.Message.Contains(
                "'acacia::transparent' must be ordered before 'acacia::temporal_anti_aliasing'",
                StringComparison.Ordinal
            )
        );

        var outOfRange = new AcaciaTemporalAntiAliasingFeatureAsset
        {
            Sharpness = 1.5f,
            CurrentFrameWeight = 0.0f,
            AntiFlicker = float.NaN,
        };
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        outOfRange.ValidateSettings(temporalId.ToString(), diagnostics);
        foreach (var field in new[] { "sharpness", "current_frame_weight", "anti_flicker" })
            Assert.Contains(diagnostics, d =>
                d.Code == "ACRP120" && d.Message.Contains(field, StringComparison.Ordinal)
            );

        var defaults = new AcaciaTemporalAntiAliasingFeatureAsset();
        Assert.Equal(TemporalAntiAliasingQuality.Medium, defaults.Quality);
        Assert.Equal(0.0f, defaults.Sharpness);
        Assert.Equal(0.1f, defaults.CurrentFrameWeight);
        Assert.Equal(0.5f, defaults.AntiFlicker);
    }

    [Fact]
    public void AcaciaRenderFeatureAsset_LoadsInheritedFields()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();

        LoadDataAsset(
            id.ToString(),
            "type = \"acacia.render3d.ssaofeature\"\nenabled = false\nradius = 1.25\nsample_count = 16"
        );

        using var handle = Assets.Load(AssetRef<AcaciaSsaoFeatureAsset>.From(id));

        Assert.True(handle.IsLoaded);
        Assert.False(handle.Asset.Enabled);
        Assert.Equal(1.25f, handle.Asset.Radius, 5);
        Assert.Equal(16, handle.Asset.SampleCount);
    }

    [Fact]
    public void AcaciaRenderFeatureAsset_LoadsEventAndOrderFields()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();

        LoadDataAsset(
            id.ToString(),
            "type = \"acacia.render3d.ssaofeature\"\n"
                + "enabled = false\nevent = \"AfterGBuffer\"\norder = 4\nradius = 1.25\n"
                + "sample_count = 16"
        );

        using var handle = Assets.Load(AssetRef<AcaciaSsaoFeatureAsset>.From(id));

        Assert.True(handle.IsLoaded);
        Assert.False(handle.Asset.Enabled);
        Assert.Equal(RenderPassEvent.AfterGBuffer, handle.Asset.Event);
        Assert.Equal(4, handle.Asset.Order);
        Assert.Equal(1.25f, handle.Asset.Radius, 5);
        Assert.Equal(16, handle.Asset.SampleCount);
    }

    [Fact]
    public void ContactShadows_LoadSettingsAndRejectInvalidRays()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        LoadDataAsset(
            id.ToString(),
            "type = \"acacia.render3d.contactshadowfeature\"\n"
                + "length = 2.0\nmax_distance = 30.0\nsteps = 24\nthickness = 0."
                + "3\nhalf_resolution = false"
        );
        using var handle = Assets.Load(AssetRef<AcaciaContactShadowFeatureAsset>.From(id));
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

    [Fact]
    public void MotionBlur_AuthorsItsAmountAndRejectsInvalidSettings()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var blurId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(opaqueId.ToString(), "type = \"acacia.render3d.opaquefeature\"");
        LoadDataAsset(
            blurId.ToString(),
            "type = \"acacia.render3d.motionblurfeature\"\namount = 0.75\nmax_blur_radius = 0.04\nsample_count = 24"
        );
        LoadDataAsset(tonemapId.ToString(), "type = \"acacia.post.tonemapfeature\"");
        LoadDataAsset(compositeId.ToString(), "type = \"acacia.post.compositefeature\"");
        var renderer = WithFeatures(
            new AcaciaRenderer3DAsset { RenderingPath = RenderingPath.Forward },
            new[] { opaqueId.ToString(), blurId.ToString(), tonemapId.ToString(), compositeId.ToString() }
        );
        Assert.Empty(renderer.Validate());
        var config = TestDataPayload.DecodeTable(renderer.ToPipelineConfigPayload());
        var settings = TestDataPayload.Table(TestDataPayload.Feature(config, "acacia::motion_blur"), "settings");
        Assert.Equal(0.75, Assert.IsType<double>(settings["amount"]), 5);
        Assert.Equal(0.04, Assert.IsType<double>(settings["max_blur_radius"]), 5);
        Assert.Equal(24L, Assert.IsType<long>(settings["sample_count"]));
        var invalid = new AcaciaMotionBlurFeatureAsset
        {
            Amount = -0.1f,
            MaxBlurRadius = 0.2f,
            SampleCount = 2,
        };
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        invalid.ValidateSettings(blurId.ToString(), diagnostics);
        Assert.Equal(3, diagnostics.Count);
        Assert.All(diagnostics, diagnostic => Assert.Equal("ACRP120", diagnostic.Code));
    }
}
