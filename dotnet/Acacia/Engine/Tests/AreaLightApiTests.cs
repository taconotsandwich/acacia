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
                "acacia_rect_light_get_range",
                "acacia_disc_light_get_range",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            var entity = NativeMethods.acacia_entity_create();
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
            Assert.Contains("entity has no RectLight component", rectError.Message);
            Assert.Contains("entity has no DiscLight component", discError.Message);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }
}
