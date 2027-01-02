using Acacia.Engine.CompilerServices;
using Acacia.Engine.Rendering2D;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void AcaciaRenderer2DAsset_DefaultValuesAndTypedApiWrapSerializedFields()
    {
        var renderer = new AcaciaRenderer2DAsset();

        Assert.Equal(45.0f, renderer.IsometricAngle);
        Assert.Equal(100.0f, renderer.PixelsPerUnit);
        Assert.Equal(PixelSnapMode.None, renderer.PixelSnapMode);
        Assert.Equal(PixelUpscaleFilter.Nearest, renderer.UpscaleFilter);

        renderer.IsometricAngle = 30.0f;
        renderer.PixelsPerUnit = 16.0f;
        renderer.PixelSnapMode = PixelSnapMode.Vertex;
        renderer.UpscaleFilter = PixelUpscaleFilter.SharpBilinear;

        Assert.Equal(30.0f, renderer.IsometricAngle);
        Assert.Equal(16.0f, renderer.PixelsPerUnit);
        Assert.Equal(PixelSnapMode.Vertex, renderer.PixelSnapMode);
        Assert.Equal(PixelUpscaleFilter.SharpBilinear, renderer.UpscaleFilter);
    }

    [Fact]
    public void AcaciaRenderer2DAsset_PipelineConfigPayloadEmitsSortSettingsInItsRendererSettings()
    {
        var renderer = new AcaciaRenderer2DAsset
        {
            IsometricAngle = 30.0f,
            PixelsPerUnit = 16.0f,
            PixelSnapMode = PixelSnapMode.Transform,
            UpscaleFilter = PixelUpscaleFilter.Linear,
        };

        var config = TestDataPayload.DecodeTable(renderer.ToPipelineConfigPayload());

        Assert.False(config.ContainsKey("isometric_angle"));
        Assert.False(config.ContainsKey("pixels_per_unit"));
        Assert.False(config.ContainsKey("pixel_snap_mode"));
        Assert.False(config.ContainsKey("upscale_filter"));
        var settings = TestDataPayload.Table(config, "settings");
        Assert.Equal(30.0, Assert.IsType<double>(settings["isometric_angle"]), 5);
        Assert.Equal(16.0, Assert.IsType<double>(settings["pixels_per_unit"]), 5);
        Assert.Equal((long)PixelSnapMode.Transform, Assert.IsType<long>(settings["pixel_snap_mode"]));
        Assert.Equal((long)PixelUpscaleFilter.Linear, Assert.IsType<long>(settings["upscale_filter"]));
    }

    [Theory]
    [InlineData(-1.0f)]
    [InlineData(91.0f)]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    public void AcaciaRenderer2DAsset_ValidateRejectsInvalidIsometricAngle(float value)
    {
        var renderer = new AcaciaRenderer2DAsset { IsometricAngle = value };

        var diagnostic = Assert.Single(renderer.ValidateForAdditiveMerge(), candidate => candidate.Code == "ACRP110");

        Assert.Contains("isometric_angle", diagnostic.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData(0.0f)]
    [InlineData(-16.0f)]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    public void AcaciaRenderer2DAsset_ValidateRejectsInvalidPixelsPerUnit(float value)
    {
        var renderer = new AcaciaRenderer2DAsset { PixelsPerUnit = value };

        var diagnostic = Assert.Single(renderer.ValidateForAdditiveMerge(), candidate => candidate.Code == "ACRP111");

        Assert.Contains("pixels_per_unit", diagnostic.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData((PixelSnapMode)3)]
    [InlineData((PixelSnapMode)255)]
    public void AcaciaRenderer2DAsset_ValidateRejectsInvalidPixelSnapMode(PixelSnapMode value)
    {
        var renderer = new AcaciaRenderer2DAsset { PixelSnapMode = value };

        var diagnostic = Assert.Single(renderer.ValidateForAdditiveMerge(), candidate => candidate.Code == "ACRP112");

        Assert.Contains("pixel_snap_mode", diagnostic.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData((PixelUpscaleFilter)3)]
    [InlineData((PixelUpscaleFilter)255)]
    public void AcaciaRenderer2DAsset_ValidateRejectsInvalidUpscaleFilter(PixelUpscaleFilter value)
    {
        var renderer = new AcaciaRenderer2DAsset { UpscaleFilter = value };

        var diagnostic = Assert.Single(renderer.ValidateForAdditiveMerge(), candidate => candidate.Code == "ACRP113");

        Assert.Contains("upscale_filter", diagnostic.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void AcaciaRenderer2DAsset_NamingEachDefaultFeature_CompilesToTheDefaultPipeline()
    {
        DataBridge.ClearCache();
        string[] featureTypes =
        {
            "acacia.render2d.spritesfeature",
            "acacia.uipaint.uiworldspacefeature",
            "acacia.post.compositefeature",
            "acacia.uipaint.uioverlayfeature",
        };
        var featureIds = new string[featureTypes.Length];
        for (int i = 0; i < featureTypes.Length; i++)
        {
            featureIds[i] = AssetId.New().ToString();
            LoadDataAsset(featureIds[i], $"type = \"{featureTypes[i]}\"");
        }
        var renderer = WithFeatures(new AcaciaRenderer2DAsset(), featureIds);

        Assert.Empty(renderer.Validate());
        Assert.Equal(AcaciaRenderer2DAsset.CreateDefaultConfigPayload(), renderer.ToPipelineConfigPayload());
    }
}
