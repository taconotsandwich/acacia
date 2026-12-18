using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class DiffusionProfileApiTests
{
    [Fact]
    public void ProfilesUseTheirCatalogIdentity()
    {
        Assert.Equal("acacia.material.diffusionprofile", Assets.CatalogTypeName<DiffusionProfileAsset>());
    }

    [Fact]
    public void AnUnloadedProfileHasNoValuesToRead()
    {
        var profile = new DiffusionProfileAsset(AssetId.New(), ulong.MaxValue);

        Assert.Throws<InvalidOperationException>(() => profile.ScatterColor);
        Assert.Throws<InvalidOperationException>(() => profile.ScatterDistance);
        Assert.Throws<InvalidOperationException>(() => profile.TransmissionTint);
        Assert.Throws<InvalidOperationException>(() => profile.Ior);
        Assert.Throws<InvalidOperationException>(() => profile.ThicknessRange);
    }
}
