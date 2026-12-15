using Acacia.Engine.Rendering2D;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class ProjectSettingsTests
{
    [Fact]
    public void AcaciaRenderer2DAsset_DefaultValuesAndTypedApiWrapSerializedFields()
    {
        var renderer = new AcaciaRenderer2DAsset();

        Assert.Equal(45.0f, renderer.isometric_angle);
        Assert.Equal(45.0f, renderer.IsometricAngle);

        renderer.IsometricAngle = 30.0f;

        Assert.Equal(30.0f, renderer.isometric_angle);
    }

    [Fact]
    public void AcaciaRenderer2DAsset_PipelineConfigPayloadEmitsSortSettings()
    {
        var renderer = new AcaciaRenderer2DAsset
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
    public void AcaciaRenderer2DAsset_ValidateRejectsInvalidIsometricAngle(float value)
    {
        var renderer = new AcaciaRenderer2DAsset { IsometricAngle = value };

        var diagnostic = Assert.Single(
            renderer.ValidateForAdditiveMerge(),
            candidate => candidate.Code == "ACRP110");

        Assert.Contains("isometric_angle", diagnostic.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void AcaciaRenderer2DAsset_NamingEachDefaultFeature_CompilesToTheDefaultPipeline()
    {
        DataBridge.ClearCache();
        string[] featureTypes =
        {
            "AcaciaSpritesFeatureAsset",
            "AcaciaUIWorldSpaceFeatureAsset",
            "AcaciaCompositeFeatureAsset",
            "AcaciaUIOverlayFeatureAsset",
        };
        var featureIds = new string[featureTypes.Length];
        for (int i = 0; i < featureTypes.Length; i++)
        {
            featureIds[i] = AssetId.New().ToString();
            LoadDataAsset(featureIds[i], $"type = \"{featureTypes[i]}\"\norder = {i}");
        }
        var renderer = new AcaciaRenderer2DAsset { feature_assets = featureIds };

        Assert.Empty(renderer.Validate());
        Assert.Equal(
            AcaciaRenderer2DAsset.CreateDefaultConfigPayload(),
            renderer.ToPipelineConfigPayload());
    }
}
