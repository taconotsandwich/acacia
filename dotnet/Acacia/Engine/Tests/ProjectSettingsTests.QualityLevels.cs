using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void AcaciaRenderQualityLevel_SetsNothingUntilTold()
    {
        var level = new AcaciaRenderQualityLevel();

        Assert.Empty(new AcaciaRenderPipelineAsset().QualityLevels);
        Assert.Null(level.RenderScale);
        Assert.Null(level.SampleCount);
        Assert.Null(level.HdrFormat);
        Assert.Empty(level.MinimumFeatures);
        Assert.True(level.DefaultCameraRenderer3D.IsEmpty);
        Assert.True(level.DefaultCameraRenderer2D.IsEmpty);
        Assert.True(level.RendererSubstitutionFor(AssetRef<AcaciaRendererAsset>.From(AssetId.New())).IsEmpty);
    }

    [Fact]
    public void AcaciaRenderQualityLevel_TypedApiWrapsSerializedFields()
    {
        var renderer3DId = AssetId.New();
        var renderer2DId = AssetId.New();
        var substituteId = AssetId.New();
        var level = new AcaciaRenderQualityLevel
        {
            RenderScale = 0.5f,
            SampleCount = 4,
            HdrFormat = HdrRenderTargetFormat.Rg11B10Ufloat,
            MinimumFeatures = ["MULTI_DRAW_INDIRECT"],
            DefaultCameraRenderer3D = AssetRef<AcaciaRenderer3DAsset>.From(renderer3DId),
            DefaultCameraRenderer2D = AssetRef<AcaciaRenderer2DAsset>.From(renderer2DId),
        };
        var renderer = AssetRef<AcaciaRendererAsset>.From(renderer3DId);

        level.SetRendererSubstitution(renderer, AssetRef<AcaciaRendererAsset>.From(substituteId));

        Assert.Equal(0.5f, level.RenderScale);
        Assert.Equal(4, level.SampleCount);
        Assert.Equal(HdrRenderTargetFormat.Rg11B10Ufloat, level.HdrFormat);
        Assert.Equal(new[] { "MULTI_DRAW_INDIRECT" }, level.MinimumFeatures);
        Assert.Equal(renderer3DId, level.DefaultCameraRenderer3D.Id);
        Assert.Equal(renderer2DId, level.DefaultCameraRenderer2D.Id);
        Assert.Equal(substituteId, level.RendererSubstitutionFor(renderer).Id);

        level.SetRendererSubstitution(renderer, AssetRef<AcaciaRendererAsset>.Empty);
        level.RenderScale = null;
        level.SampleCount = null;

        Assert.True(level.RendererSubstitutionFor(renderer).IsEmpty);
        Assert.Null(level.RenderScale);
        Assert.Null(level.SampleCount);
    }

    [Fact]
    public void AcaciaRenderQualityLevel_RejectsValuesTheNativeReaderRejects()
    {
        var level = new AcaciaRenderQualityLevel();

        Assert.Throws<ArgumentOutOfRangeException>(() => level.RenderScale = 0.0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => level.RenderScale = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => level.SampleCount = 3);
        Assert.Throws<ArgumentException>(() =>
            level.SetRendererSubstitution(
                AssetRef<AcaciaRendererAsset>.Empty,
                AssetRef<AcaciaRendererAsset>.From(AssetId.New())
            )
        );
        Assert.Throws<ArgumentException>(() => new AcaciaRenderPipelineAsset { QualityLevels = [null!] });
        Assert.Null(level.RenderScale);
        Assert.Null(level.SampleCount);
    }

    [Fact]
    public void AcaciaRenderPipeline_QualityLevelRejectsANegativeLevel()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => AcaciaRenderPipeline.QualityLevel = -1);
    }

    [Fact]
    public void AcaciaRenderPipeline_QualityLevelSetToNullReturnsToAutomaticSelection()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering.quality-level",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_test_world_assemble_renderers",
                "acacia_render_pipeline_get_quality_level",
                "acacia_render_pipeline_set_quality_level"
            )
        )
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal(StatusCode.Ok, NativeTestFixtures.acacia_test_world_assemble_renderers(2));
            Assert.Null(AcaciaRenderPipeline.QualityLevel);

            AcaciaRenderPipeline.QualityLevel = 1;
            Assert.Equal(1, AcaciaRenderPipeline.QualityLevel);
            AcaciaRenderPipeline.QualityLevel = null;
            Assert.Null(AcaciaRenderPipeline.QualityLevel);

            Assert.Throws<InvalidOperationException>(() => AcaciaRenderPipeline.QualityLevel = 2);
            Assert.Null(AcaciaRenderPipeline.QualityLevel);
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_ReadsTheSavedQualityLevels()
    {
        DataBridge.ClearCache();
        var rendererId = AssetId.New();
        var substituteId = AssetId.New();
        LoadDataAsset(
            "settings://render_pipeline",
            $"""
            type = "AcaciaRenderPipelineAsset"
            default_camera3d_renderer = "{rendererId}"

            [[quality_levels]]

            [[quality_levels]]
            default_camera3d_renderer = "{substituteId}"
            render_scale = 0.5
            sample_count = 4
            hdr_format = 2
            minimum_features = ["MULTI_DRAW_INDIRECT"]

            [quality_levels.renderer_substitutions]
            "{rendererId}" = "{substituteId}"
            """
        );

        var settings = ProjectSettings.Get<AcaciaRenderPipelineAsset>();

        Assert.Equal(2, settings.QualityLevels.Count);
        var low = settings.QualityLevels[0];
        Assert.Null(low.RenderScale);
        Assert.Null(low.SampleCount);
        Assert.Null(low.HdrFormat);
        Assert.True(low.DefaultCameraRenderer3D.IsEmpty);
        var high = settings.QualityLevels[1];
        Assert.Equal(0.5f, high.RenderScale);
        Assert.Equal(4, high.SampleCount);
        Assert.Equal(HdrRenderTargetFormat.Rg11B10Ufloat, high.HdrFormat);
        Assert.Equal(new[] { "MULTI_DRAW_INDIRECT" }, high.MinimumFeatures);
        Assert.Equal(substituteId, high.DefaultCameraRenderer3D.Id);
        Assert.Equal(substituteId, high.RendererSubstitutionFor(AssetRef<AcaciaRendererAsset>.From(rendererId)).Id);
        Assert.Equal(rendererId, settings.DefaultCameraRenderer3D.Id);
    }

    [Fact]
    public void AcaciaRenderPipelineAsset_ValidateNamesTheQualityLevelOfAnInvalidValue()
    {
        DataBridge.ClearCache();
        LoadDataAsset(
            "settings://render_pipeline",
            """
            type = "AcaciaRenderPipelineAsset"

            [[quality_levels]]
            render_scale = 1.0

            [[quality_levels]]
            render_scale = 0.0
            sample_count = 3
            """
        );

        var messages = ProjectSettings
            .Get<AcaciaRenderPipelineAsset>()
            .Validate()
            .Select(diagnostic => diagnostic.Message);

        Assert.Contains(
            "Render pipeline quality_levels[1].render_scale must be finite and greater than zero.",
            messages
        );
        Assert.Contains("Render pipeline quality_levels[1].sample_count must be 1, 2, 4, or 8.", messages);
        Assert.DoesNotContain(messages, message => message.Contains("quality_levels[0]", StringComparison.Ordinal));
    }
}
