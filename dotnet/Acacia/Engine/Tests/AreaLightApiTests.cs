using System.Numerics;
using Acacia.Engine.Lighting3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AreaLightApiTests
{
    [Fact]
    public void AreaRangeGettersPropagateNativeReadErrors()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "lighting3d.area-range",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_entity_create",
                "acacia_light3d_get",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            var entity = new EntityRef(NativeMethods.acacia_entity_create());
            var rect = new RectLight(entity);
            var disc = new DiscLight(entity);
            var rectError = Assert.Throws<InvalidOperationException>(() =>
            {
                _ = rect.Range;
            });
            var discError = Assert.Throws<InvalidOperationException>(() =>
            {
                _ = disc.Range;
            });
            Assert.Contains("entity has no Light component", rectError.Message);
            Assert.Contains("entity has no Light component", discError.Message);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }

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
