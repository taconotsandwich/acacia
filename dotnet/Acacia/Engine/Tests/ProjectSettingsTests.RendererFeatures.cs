using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Theory]
    [InlineData("AcaciaUIWorldSpaceFeatureAsset", false)]
    [InlineData("AcaciaUIScreenCameraFeatureAsset", true)]
    public void AcaciaRenderer2DAsset_ValidateUIDepthRequirements(string featureType, bool requiresDepth)
    {
        DataBridge.ClearCache();
        var spritesId = AssetId.New();
        var worldUIId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            spritesId.ToString(),
            "type = \"AcaciaSpritesFeatureAsset\"");
        LoadDataAsset(
            worldUIId.ToString(),
            $"type = \"{featureType}\"\norder = 1");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeatureAsset\"\norder = 2");
        var s = new AcaciaRenderer2DAsset
        {
            feature_assets = new[] { spritesId.ToString(), worldUIId.ToString(), compositeId.ToString() },
        };

        var diagnostics = s.Validate();
        if (requiresDepth)
            Assert.Contains(diagnostics, d => d.Code == "ACRP109" && d.Message.Contains("depth:depth", StringComparison.Ordinal));
        else
            Assert.Empty(diagnostics);
    }
    [Fact]
    public void AcaciaRenderer3DAsset_ValidateRejects2DOnlyFeature()
    {
        DataBridge.ClearCache();
        var spritesId = AssetId.New();
        LoadDataAsset(
            spritesId.ToString(),
            "type = \"AcaciaSpritesFeatureAsset\"");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { spritesId.ToString() },
        };

        Assert.Contains(s.Validate(), d => d.Code == "ACRP113" && d.Message.Contains("2D-only", StringComparison.Ordinal));
    }
    [Theory]
    [InlineData("AcaciaOpaqueFeatureAsset")]
    [InlineData("AcaciaWorldSpritesFeatureAsset")]
    public void AcaciaRenderer2DAsset_ValidateRejects3DOnlyFeature(string featureType)
    {
        DataBridge.ClearCache();
        var featureId = AssetId.New();
        LoadDataAsset(
            featureId.ToString(),
            $"type = \"{featureType}\"");
        var s = new AcaciaRenderer2DAsset
        {
            feature_assets = new[] { featureId.ToString() },
        };

        Assert.Contains(s.Validate(), d => d.Code == "ACRP113" && d.Message.Contains("3D-only", StringComparison.Ordinal));
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateAcceptsForwardPlusFeatureSet()
    {
        DataBridge.ClearCache();
        var forwardPlusId = AssetId.New();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            forwardPlusId.ToString(),
            "type = \"AcaciaLightClustersFeatureAsset\"");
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
            RenderingPath = RenderingPath.ForwardPlus,
            feature_assets = new[] { forwardPlusId.ToString(), opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString() },
        };

        Assert.Empty(s.Validate());
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateRejectsForwardPlusMissingOrWrongOrder()
    {
        DataBridge.ClearCache();
        var forwardPlusId = AssetId.New();
        var opaqueId = AssetId.New();
        var tonemapId = AssetId.New();
        var compositeId = AssetId.New();
        LoadDataAsset(
            forwardPlusId.ToString(),
            "type = \"AcaciaLightClustersFeatureAsset\"\norder = 3");
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeatureAsset\"");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeatureAsset\"\norder = 1");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeatureAsset\"\norder = 2");

        var missing = new AcaciaRenderer3DAsset
        {
            RenderingPath = RenderingPath.ForwardPlus,
            feature_assets = new[] { opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString() },
        };
        var wrongOrder = new AcaciaRenderer3DAsset
        {
            RenderingPath = RenderingPath.ForwardPlus,
            feature_assets = new[] { opaqueId.ToString(), tonemapId.ToString(), compositeId.ToString(), forwardPlusId.ToString() },
        };

        Assert.Contains(missing.Validate(), d => d.Code == "ACRP108");
        Assert.Contains(wrongOrder.Validate(), d => d.Code == "ACRP109");
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateForAdditiveMergeAcceptsPartialDeferredAsset()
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
            "type = \"AcaciaBloomFeatureAsset\"\norder = 2\nthreshold = 1.0\nintensity = 0.8\nscatter = 0.7\nmax_iterations = 6");
        var s = new AcaciaRenderer3DAsset
        {
            RenderingPath = RenderingPath.Deferred,
            feature_assets = new[] { bloomId.ToString() },
        };

        Assert.Contains(s.Validate(), d => d.Code == "ACRP108");
        Assert.Empty(s.ValidateForAdditiveMerge());
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateForAdditiveMergeStillRejectsInvalidFeatureSettings()
    {
        // Intrinsic per-feature validity is still enforced in additive mode --
        // only the self-completeness/whole-pipeline-ordering checks are dropped.
        DataBridge.ClearCache();
        var bloomId = AssetId.New();
        LoadDataAsset(
            bloomId.ToString(),
            "type = \"AcaciaBloomFeatureAsset\"\nthreshold = -1.0\nintensity = 0.8\nscatter = 0.7\nmax_iterations = 6");
        var s = new AcaciaRenderer3DAsset
        {
            RenderingPath = RenderingPath.Deferred,
            feature_assets = new[] { bloomId.ToString() },
        };

        Assert.NotEmpty(s.ValidateForAdditiveMerge());
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateAcceptsNativePostFeatureSet()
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
            "type = \"AcaciaOpaqueFeatureAsset\"");
        LoadDataAsset(
            bloomId.ToString(),
            "type = \"AcaciaBloomFeatureAsset\"\norder = 1");
        LoadDataAsset(
            colorGradingId.ToString(),
            "type = \"AcaciaColorGradingFeatureAsset\"\norder = 2");
        LoadDataAsset(
            tonemapId.ToString(),
            "type = \"AcaciaTonemapFeatureAsset\"\norder = 3");
        LoadDataAsset(
            antiAliasingId.ToString(),
            "type = \"AcaciaAntiAliasingFeatureAsset\"\norder = 4");
        LoadDataAsset(
            compositeId.ToString(),
            "type = \"AcaciaCompositeFeatureAsset\"\norder = 5");
        var s = new AcaciaRenderer3DAsset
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
    public void AcaciaRenderer3DAsset_ValidateRejectsInvalidAdvancedPostSettings()
    {
        DataBridge.ClearCache();
        // An undeclared mode stops at the enum rule when the asset loads.
        Assert.Equal(
            "mode: 2 is not a declared ColorGradingMode value.",
            Assert.Throws<TreeValueException>(() => LoadDataAsset(
                AssetId.New().ToString(),
                "type = \"AcaciaColorGradingFeatureAsset\"\nmode = 2")).Message);
        Assert.Equal(
            "mode: 3 is not a declared AntiAliasingMode value.",
            Assert.Throws<TreeValueException>(() => LoadDataAsset(
                AssetId.New().ToString(),
                "type = \"AcaciaAntiAliasingFeatureAsset\"\nmode = 3")).Message);

        var colorGradingId = AssetId.New();
        LoadDataAsset(
            colorGradingId.ToString(),
            "type = \"AcaciaColorGradingFeatureAsset\"\nmode = \"Simple\"\nlut = \"Assets/Luts/filmic.cube\"");
        var colorDiagnostics = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { colorGradingId.ToString() },
        }.Validate();
        Assert.Contains(colorDiagnostics, d => d.Code == "ACRP112" && d.Message.Contains("lut", StringComparison.Ordinal) && d.Message.Contains("LUT", StringComparison.Ordinal));

        // Validation still guards a mode set from code.
        var modeDiagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        new AcaciaColorGradingFeatureAsset { mode = (ColorGradingMode)2 }.ValidateSettings("color", modeDiagnostics);
        new AcaciaAntiAliasingFeatureAsset { mode = (AntiAliasingMode)3 }.ValidateSettings("taa", modeDiagnostics);
        Assert.Contains(modeDiagnostics, d => d.Code == "ACRP120" && d.Message.Contains("mode", StringComparison.Ordinal) && d.Message.Contains("Off or Simple", StringComparison.Ordinal));
        Assert.Contains(modeDiagnostics, d => d.Code == "ACRP120" && d.Message.Contains("mode", StringComparison.Ordinal) && d.Message.Contains("None or Fxaa", StringComparison.Ordinal));
    }

    [Fact]
    public void AcaciaRenderer3DAsset_PipelineConfigPayloadSerializesDisabledNativePostFeatures()
    {
        DataBridge.ClearCache();
        var opaqueId = AssetId.New();
        var bloomId = AssetId.New();
        LoadDataAsset(
            opaqueId.ToString(),
            "type = \"AcaciaOpaqueFeatureAsset\"");
        LoadDataAsset(
            bloomId.ToString(),
            "type = \"AcaciaBloomFeatureAsset\"\nenabled = false\norder = 1");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { opaqueId.ToString(), bloomId.ToString() },
        };

        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        Assert.Equal(true, TestDataPayload.Feature(config, "acacia::opaque_unlit")["enabled"]);
        Assert.Equal(false, TestDataPayload.Feature(config, "acacia::bloom")["enabled"]);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_PipelineConfigPayloadRejectsEnabledUnsupportedFeature()
    {
        DataBridge.ClearCache();
        var skinnedId = AssetId.New();
        LoadDataAsset(
            skinnedId.ToString(),
            "type = \"AcaciaSkinnedMeshFeatureAsset\"\nenabled = true");
        var s = new AcaciaRenderer3DAsset
        {
            feature_assets = new[] { skinnedId.ToString() },
        };

        var diagnostics = s.Validate();
        var ex = Assert.Throws<InvalidOperationException>(() => s.ToPipelineConfigPayload());

        Assert.Contains(diagnostics, d => d.Code == "ACRP112" && d.Message.Contains("unsupported feature", StringComparison.Ordinal));
        Assert.Contains("unsupported", ex.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_PipelineConfigPayloadSerializesDisabledWorldSprites()
    {
        var s = Renderer3DNaming(
            ("AcaciaOpaqueFeatureAsset", true),
            ("AcaciaWorldSpritesFeatureAsset", false),
            ("AcaciaTonemapFeatureAsset", true),
            ("AcaciaCompositeFeatureAsset", true));

        s.RenderingPath = RenderingPath.Forward;

        Assert.Empty(s.Validate());
        var config = TestDataPayload.DecodeTable(s.ToPipelineConfigPayload());
        Assert.Equal(false, TestDataPayload.Feature(config, "acacia::world_sprites")["enabled"]);
    }

    [Fact]
    public void AcaciaRenderer3DAsset_ValidateOrdersWorldSpritesBeforeTonemap()
    {
        var s = Renderer3DNaming(
            ("AcaciaOpaqueFeatureAsset", true),
            ("AcaciaTonemapFeatureAsset", true),
            ("AcaciaWorldSpritesFeatureAsset", true),
            ("AcaciaCompositeFeatureAsset", true));

        Assert.Contains(
            s.Validate(),
            d => d.Code == "ACRP109"
                && d.Message.Contains("'acacia::world_sprites' must be ordered before 'acacia::tonemap'", StringComparison.Ordinal));
    }

    /// A 3D renderer naming one feature asset of each type, in order.
    private static AcaciaRenderer3DAsset Renderer3DNaming(params (string Type, bool Enabled)[] features)
    {
        DataBridge.ClearCache();
        var featureIds = new string[features.Length];
        for (int i = 0; i < features.Length; i++)
        {
            featureIds[i] = AssetId.New().ToString();
            var enabled = features[i].Enabled ? "true" : "false";
            LoadDataAsset(featureIds[i], $"type = \"{features[i].Type}\"\nenabled = {enabled}\norder = {i}");
        }
        return new AcaciaRenderer3DAsset { feature_assets = featureIds };
    }
}
