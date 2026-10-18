using Acacia.Engine.Rendering2D;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void AcaciaRendererAsset2D_DefaultValuesAndTypedApiWrapSerializedFields()
    {
        var renderer = new AcaciaRendererAsset2D();

        Assert.Equal(45.0f, renderer.isometric_angle);
        Assert.Equal(45.0f, renderer.IsometricAngle);

        renderer.IsometricAngle = 30.0f;

        Assert.Equal(30.0f, renderer.isometric_angle);
    }

    [Fact]
    public void AcaciaRendererAsset2D_PipelineConfigPayloadEmitsSortSettings()
    {
        var renderer = new AcaciaRendererAsset2D
        {
            IsometricAngle = 30.0f,
        };

        var config = TestDataPayload.DecodeTable(renderer.ToPipelineConfigPayload());

        Assert.Equal(30.0, Assert.IsType<double>(config["isometric_angle"]), 5);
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
