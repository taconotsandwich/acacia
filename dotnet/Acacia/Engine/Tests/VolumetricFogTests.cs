using Acacia.Engine.Environments;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class VolumetricFogTests
{
    [Fact]
    public unsafe void NativeFogRejectsInvalidDataBeforeWorldAccess()
    {
        Assert.True(
            NativeFfiFixture.IsAvailable("environment.fog", "acacia_environment_fog_get", "acacia_environment_fog_set")
        );
        var data = new FfiVolumetricFog
        {
            Density = 0.1f,
            Scattering = 0.5f,
            Anisotropy = 1f,
        };
        Assert.Equal(
            StatusCode.InvalidArgument,
            NativeMethods.acacia_environment_fog_set(new Entity { Bits = 1 }, (nint)(&data))
        );
        Assert.Equal(StatusCode.InvalidArgument, NativeMethods.acacia_environment_fog_get(new Entity { Bits = 1 }, 0));
    }

    [Fact]
    public void FogRejectsInvalidValuesBeforeReadingNativeState()
    {
        var fog = new VolumetricFog(new EntityRef(new Entity { Bits = 1 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => fog.Density = -0.1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => fog.Scattering = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => fog.Absorption = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => fog.Anisotropy = 1f);
        Assert.Throws<ArgumentOutOfRangeException>(() => fog.Anisotropy = -1f);
    }

    [Fact]
    public void FogQualitySerializesAndRejectsInvalidGridDimensions()
    {
        var feature = new AcaciaVolumetricFeatureAsset
        {
            GridWidth = 48,
            GridHeight = 32,
            DepthSlices = 40,
        };
        Assert.Equal(AcaciaRenderFeatureIds.Volumetric, feature.FeatureId);
        Assert.True(AcaciaRendererAsset.IsNativeBackedFeatureId(feature.FeatureId));
        Assert.Equal(3, feature.GetSettings().Count);
        var diagnostics = new List<AcaciaRenderPipelineDiagnostic>();
        feature.ValidateSettings("fog", diagnostics);
        Assert.Empty(diagnostics);
        feature.DepthSlices = 0;
        feature.ValidateSettings("fog", diagnostics);
        Assert.NotEmpty(diagnostics);
    }
}
