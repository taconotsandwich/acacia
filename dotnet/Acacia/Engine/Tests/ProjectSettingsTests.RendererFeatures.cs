using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void AcaciaRendererAsset2D_ValidateRejectsWorldUiWithoutDepth()
    {
        DataBridge.ClearCache();
        var render2dId = AssetId.New();
        var worldUiId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            render2dId.ToString(),
            "type = \"AcaciaRenderFeature2D\"");
        LoadDataAsset(
            worldUiId.ToString(),
            "type = \"AcaciaUiWorldSpaceFeature\"\norder = 1");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\norder = 2");
        var s = new AcaciaRendererAsset2D
        {
            feature_assets = new[] { render2dId.ToString(), worldUiId.ToString(), compositeId.ToString() },
        };

        Assert.Contains(s.Validate(), d => d.Code == "ACRP109" && d.Message.Contains("depth:depth", StringComparison.Ordinal));
    }
    [Fact]
    public void AcaciaRendererAsset3D_ValidateRejects2DOnlyFeature()
    {
        DataBridge.ClearCache();
        var render2dId = AssetId.New();
        LoadDataAsset(
            render2dId.ToString(),
            "type = \"AcaciaRenderFeature2D\"");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { render2dId.ToString() },
        };

        Assert.Contains(s.Validate(), d => d.Code == "ACRP113" && d.Message.Contains("2D-only", StringComparison.Ordinal));
    }
    [Fact]
    public void AcaciaRendererAsset2D_ValidateRejects3DOnlyFeature()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"");
        var s = new AcaciaRendererAsset2D
        {
            feature_assets = new[] { opaqueId.ToString() },
        };

        Assert.Contains(s.Validate(), d => d.Code == "ACRP113" && d.Message.Contains("3D-only", StringComparison.Ordinal));
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateAcceptsForwardPlusFeatureSet()
    {
        DataBridge.ClearCache();
        var forwardPlusId = AssetId.New();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            forwardPlusId.ToString(),
            "type = \"AcaciaForwardPlusLightingFeature\"");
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
            RenderingPath = AcaciaRendererPath.ForwardPlus,
            feature_assets = new[] { forwardPlusId.ToString(), opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString() },
        };

        Assert.Empty(s.Validate());
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateRejectsForwardPlusMissingOrWrongOrder()
    {
        DataBridge.ClearCache();
        var forwardPlusId = AssetId.New();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            forwardPlusId.ToString(),
            "type = \"AcaciaForwardPlusLightingFeature\"\norder = 3");
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\norder = 1");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\norder = 2");

        var missing = new AcaciaRendererAsset3D
        {
            RenderingPath = AcaciaRendererPath.ForwardPlus,
            feature_assets = new[] { opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString() },
        };
        var wrongOrder = new AcaciaRendererAsset3D
        {
            RenderingPath = AcaciaRendererPath.ForwardPlus,
            feature_assets = new[] { opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString(), forwardPlusId.ToString() },
        };

        Assert.Contains(missing.Validate(), d => d.Code == "ACRP108");
        Assert.Contains(wrongOrder.Validate(), d => d.Code == "ACRP109");
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateForAdditiveMergeAcceptsPartialDeferredAsset()
    {
        // A deferred renderer that only layers a post-process (bloom) onto the
        // plugin baseline: it intentionally omits gbuffer/deferred_lighting (the
        // plugins supply them). Full Validate() rejects it for incompleteness
        // (ACRP108); the additive variant accepts it because the baseline owns
        // those passes and the native merge re-validates the merged whole.
        DataBridge.ClearCache();
        var bloomId = AssetId.New();
        LoadDataAsset(
            bloomId.ToString(),
            "type = \"AcaciaBloomFeature\"\norder = 2\nthreshold = 1.0\nintensity = 0.8\nscatter = 0.7\nmax_iterations = 6");
        var s = new AcaciaRendererAsset3D
        {
            RenderingPath = AcaciaRendererPath.Deferred,
            feature_assets = new[] { bloomId.ToString() },
        };

        Assert.Contains(s.Validate(), d => d.Code == "ACRP108");
        Assert.Empty(s.ValidateForAdditiveMerge());
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateForAdditiveMergeStillRejectsInvalidFeatureSettings()
    {
        // Intrinsic per-feature validity is still enforced in additive mode --
        // only the self-completeness/whole-pipeline-ordering checks are dropped.
        DataBridge.ClearCache();
        var bloomId = AssetId.New();
        LoadDataAsset(
            bloomId.ToString(),
            "type = \"AcaciaBloomFeature\"\nthreshold = -1.0\nintensity = 0.8\nscatter = 0.7\nmax_iterations = 6");
        var s = new AcaciaRendererAsset3D
        {
            RenderingPath = AcaciaRendererPath.Deferred,
            feature_assets = new[] { bloomId.ToString() },
        };

        Assert.NotEmpty(s.ValidateForAdditiveMerge());
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateAcceptsNativePostFeatureSet()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var bloomId = AssetId.New();
        var colorGradingId = AssetId.New();
        var tonemapId = AssetId.New();
        var antiAliasingId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"");
        LoadDataAsset(
            bloomId.ToString(),
            "type = \"AcaciaBloomFeature\"\norder = 1");
        LoadDataAsset(
            colorGradingId.ToString(),
            "type = \"AcaciaColorGradingFeature\"\norder = 2");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeature\"\norder = 3");
        LoadDataAsset(
            antiAliasingId.ToString(),
            "type = \"AcaciaAntiAliasingFeature\"\norder = 4");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeature\"\norder = 5");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[]
            {
                opaqueId.ToString(),
                bloomId.ToString(),
                colorGradingId.ToString(),
                tonemapId.ToString(),
                antiAliasingId.ToString(),
                compositeId.ToString(),
            },
        };

        var diagnostics = s.Validate();

        Assert.DoesNotContain(diagnostics, d => d.Code == "ACRP112");
    }

    [Fact]
    public void AcaciaRendererAsset3D_ValidateRejectsInvalidAdvancedPostSettings()
    {
        DataBridge.ClearCache();
        var colorGradingId = AssetId.New();
        var smaaId = AssetId.New();
        var taaId = AssetId.New();
        LoadDataAsset(
            colorGradingId.ToString(),
            "type = \"AcaciaColorGradingFeature\"\nmode = 2\nlut = \"Assets/Luts/filmic.cube\"");
        LoadDataAsset(
            smaaId.ToString(),
            "type = \"AcaciaAntiAliasingFeature\"\nmode = 2");
        LoadDataAsset(
            taaId.ToString(),
            "type = \"AcaciaAntiAliasingFeature\"\nmode = 3");

        var colorDiagnostics = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { colorGradingId.ToString() },
        }.Validate();
        var smaaDiagnostics = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { smaaId.ToString() },
        }.Validate();
        var taaDiagnostics = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { taaId.ToString() },
        }.Validate();

        Assert.Contains(colorDiagnostics, d => d.Code == "ACRP120" && d.Message.Contains("mode", StringComparison.Ordinal) && d.Message.Contains("Off or Simple", StringComparison.Ordinal));
        Assert.Contains(colorDiagnostics, d => d.Code == "ACRP112" && d.Message.Contains("lut", StringComparison.Ordinal) && d.Message.Contains("LUT", StringComparison.Ordinal));
        Assert.Contains(smaaDiagnostics, d => d.Code == "ACRP120" && d.Message.Contains("mode", StringComparison.Ordinal) && d.Message.Contains("None or Fxaa", StringComparison.Ordinal));
        Assert.Contains(taaDiagnostics, d => d.Code == "ACRP120" && d.Message.Contains("mode", StringComparison.Ordinal) && d.Message.Contains("None or Fxaa", StringComparison.Ordinal));
    }

    [Fact]
    public void AcaciaRendererAsset3D_PipelineConfigPayloadSerializesDisabledNativePostFeatures()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var bloomId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeature\"");
        LoadDataAsset(
            bloomId.ToString(),
            "type = \"AcaciaBloomFeature\"\nenabled = false\norder = 1");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { opaqueId.ToString(), bloomId.ToString() },
        };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        Assert.Equal(true, TestDataPayload.Feature(config, "acacia::opaque_unlit")["enabled"]);
        Assert.Equal(false, TestDataPayload.Feature(config, "acacia::bloom")["enabled"]);
    }

    [Fact]
    public void AcaciaRendererAsset3D_PipelineConfigPayloadRejectsEnabledUnsupportedFeature()
    {
        DataBridge.ClearCache();
        var skinnedId = AssetId.New();
        LoadDataAsset(
            skinnedId.ToString(),
            "type = \"AcaciaSkinnedMeshFeature\"\nenabled = true");
        var s = new AcaciaRendererAsset3D
        {
            feature_assets = new[] { skinnedId.ToString() },
        };

        var diagnostics = s.Validate();
        var ex = Assert.Throws<InvalidOperationException>(() => s.ToPipelineConfigPayload());

        Assert.Contains(diagnostics, d => d.Code == "ACRP112" && d.Message.Contains("unsupported feature", StringComparison.Ordinal));
        Assert.Contains("unsupported", ex.Message, StringComparison.Ordinal);
    }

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
            new AcaciaForwardPlusLightingFeature(),
            new AcaciaGBufferFeature(),
            new AcaciaDepthCopyFeature(),
            new AcaciaDecalFeature(),
            new AcaciaSsaoFeature(),
            new AcaciaDeferredLightingFeature(),
            new AcaciaSkyboxFeature(),
            new AcaciaHizFeature(),
            new AcaciaSsrFeature(),
            new AcaciaBloomFeature(),
            new AcaciaColorGradingFeature(),
            new AcaciaAntiAliasingFeature(),
            new AcaciaTonemapFeature(),
            new AcaciaRenderFeature2D(),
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
                AcaciaRenderFeatureIds.ForwardPlusLighting,
                AcaciaRenderFeatureIds.GBuffer,
                AcaciaRenderFeatureIds.DepthCopy,
                AcaciaRenderFeatureIds.Decals,
                AcaciaRenderFeatureIds.Ssao,
                AcaciaRenderFeatureIds.DeferredLighting,
                AcaciaRenderFeatureIds.Skybox,
                AcaciaRenderFeatureIds.HizBuild,
                AcaciaRenderFeatureIds.Ssr,
                AcaciaRenderFeatureIds.Bloom,
                AcaciaRenderFeatureIds.ColorGrading,
                AcaciaRenderFeatureIds.AntiAliasing,
                AcaciaRenderFeatureIds.Tonemap,
                AcaciaRenderFeatureIds.Render2D,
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
        Assert.True(new AcaciaForwardPlusLightingFeature().IsNativeBacked);
        Assert.True(new AcaciaOpaqueFeature().IsNativeBacked);
        Assert.True(new AcaciaTransparentFeature().IsNativeBacked);
        Assert.True(new AcaciaGBufferFeature().IsNativeBacked);
        Assert.True(new AcaciaDepthCopyFeature().IsNativeBacked);
        Assert.True(new AcaciaDecalFeature().IsNativeBacked);
        Assert.True(new AcaciaSsaoFeature().IsNativeBacked);
        Assert.True(new AcaciaDeferredLightingFeature().IsNativeBacked);
        Assert.True(new AcaciaSkyboxFeature().IsNativeBacked);
        Assert.True(new AcaciaBloomFeature().IsNativeBacked);
        Assert.True(new AcaciaColorGradingFeature().IsNativeBacked);
        Assert.True(new AcaciaAntiAliasingFeature().IsNativeBacked);
        Assert.True(new AcaciaTonemapFeature().IsNativeBacked);
        Assert.True(new AcaciaRenderFeature2D().IsNativeBacked);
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
            AcaciaRenderFeatureIdValues.ForwardPlusLighting,
            AcaciaRenderFeatureIdValues.OpaqueUnlit,
            AcaciaRenderFeatureIdValues.Transparent,
            AcaciaRenderFeatureIdValues.GBuffer,
            AcaciaRenderFeatureIdValues.DepthCopy,
            AcaciaRenderFeatureIdValues.Decals,
            AcaciaRenderFeatureIdValues.Ssao,
            AcaciaRenderFeatureIdValues.DeferredLighting,
            AcaciaRenderFeatureIdValues.Skybox,
            AcaciaRenderFeatureIdValues.Bloom,
            AcaciaRenderFeatureIdValues.ColorGrading,
            AcaciaRenderFeatureIdValues.AntiAliasing,
            AcaciaRenderFeatureIdValues.Tonemap,
            AcaciaRenderFeatureIdValues.Render2D,
            AcaciaRenderFeatureIdValues.UiOverlay,
            AcaciaRenderFeatureIdValues.UiScreenCamera,
            AcaciaRenderFeatureIdValues.UiWorldSpace,
            AcaciaRenderFeatureIdValues.Composite,
            AcaciaRenderFeatureIdValues.IndirectDraw,
        }.OrderBy(value => value, StringComparer.Ordinal).ToArray();

        Assert.Equal(expected, nativeBackedIds);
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

    private static void LoadDataAsset(string id, string toml)
    {
        var assetId = id.StartsWith("settings://", StringComparison.Ordinal)
            ? AssetId.FromStableName(id)
            : AssetId.Parse(id);
        Assert.Equal(0, DataBridge.CacheDataAsset(assetId, TestDataPayload.Encode(toml)));
    }
}
