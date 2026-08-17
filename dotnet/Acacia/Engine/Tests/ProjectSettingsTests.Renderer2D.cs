using Acacia.Engine.Rendering2D;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void AcaciaRendererAsset2D_DefaultValuesAndTypedApiWrapSerializedFields()
    {
        var renderer = new AcaciaRendererAsset2D();

        Assert.Equal(1.0f, renderer.y_sort_scale);
        Assert.Equal(1.0f, renderer.YSortScale);
        Assert.Equal(45.0f, renderer.isometric_angle);
        Assert.Equal(45.0f, renderer.IsometricAngle);

        renderer.YSortScale = 100.0f;
        renderer.IsometricAngle = 30.0f;

        Assert.Equal(100.0f, renderer.y_sort_scale);
        Assert.Equal(30.0f, renderer.isometric_angle);
    }

    [Fact]
    public void AcaciaRendererAsset2D_PipelineConfigPayloadEmitsSortSettings()
    {
        var renderer = new AcaciaRendererAsset2D
        {
            YSortScale = 100.0f,
            IsometricAngle = 30.0f,
        };

        var config = TestDataPayload.DecodeTable(renderer.ToPipelineConfigPayload());

        Assert.Equal(100.0, Assert.IsType<double>(config["y_sort_scale"]), 5);
        Assert.Equal(30.0, Assert.IsType<double>(config["isometric_angle"]), 5);
    }

    [Theory]
    [InlineData(0.0f)]
    [InlineData(-1.0f)]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    public void AcaciaRendererAsset2D_ValidateRejectsInvalidYSortScale(float value)
    {
        var renderer = new AcaciaRendererAsset2D { YSortScale = value };

        var diagnostic = Assert.Single(
            renderer.ValidateForAdditiveMerge(),
            candidate => candidate.Code == "ACRP110");

        Assert.Contains("y_sort_scale", diagnostic.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData(-1.0f)]
    [InlineData(91.0f)]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    public void AcaciaRendererAsset2D_ValidateRejectsInvalidIsometricAngle(float value)
    {
        var renderer = new AcaciaRendererAsset2D { IsometricAngle = value };

        var diagnostic = Assert.Single(
            renderer.ValidateForAdditiveMerge(),
            candidate => candidate.Code == "ACRP110");

        Assert.Contains("isometric_angle", diagnostic.Message, StringComparison.Ordinal);
    }
}
