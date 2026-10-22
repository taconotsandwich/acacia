using System.Numerics;
using Acacia.Engine.Lighting3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AreaLightApiTests
{
    [Fact]
    public void RectLightRejectsInvalidShapeAndFluxBeforeNativeCall()
    {
        var light = new RectLight(new EntityRef(new Entity { Bits = 1 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => light.Size = Vector2.Zero);
        Assert.Throws<ArgumentOutOfRangeException>(() => light.Size = new Vector2(1, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => light.Intensity = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => light.ShadowResolution = 0);
    }

    [Fact]
    public void DiscLightRejectsInvalidShapeAndFluxBeforeNativeCall()
    {
        var light = new DiscLight(new EntityRef(new Entity { Bits = 2 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => light.Radius = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => light.Radius = float.PositiveInfinity);
        Assert.Throws<ArgumentOutOfRangeException>(() => light.Intensity = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => light.ShadowResolution = 0);
    }
}
