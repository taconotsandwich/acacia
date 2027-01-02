using Acacia.Engine.CompilerServices;
using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void AcaciaRenderPipelineAsset_ReadsTheSavedQualityLevels()
    {
        DataBridge.ClearCache();
        var rendererId = AssetId.New();
        var substituteId = AssetId.New();
        LoadDataAsset(
            "settings://render_pipeline",
            $"""
            type = "acacia.render.renderpipeline"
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
            type = "acacia.render.renderpipeline"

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
