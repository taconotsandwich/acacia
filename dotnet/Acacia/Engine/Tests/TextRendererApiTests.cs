using Acacia.Engine.Rendering;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TextRendererApiTests
{
    [Theory]
    [InlineData(0f)]
    [InlineData(-1f)]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    public void AddRejectsInvalidWorldSizingBeforeAccessingAnEntity(float invalid)
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => TextRenderer.Add(default, fontSize: invalid));
        Assert.Throws<ArgumentOutOfRangeException>(() => TextRenderer.Add(default, pixelsPerUnit: invalid));
    }

    [Fact]
    public void TextAndWrapWidthValidateBeforeNativeAccess()
    {
        var renderer = new TextRenderer(default);
        Assert.Throws<ArgumentNullException>(() => renderer.Text = null!);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.Text = new string('x', 1_048_577));
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.MaxWidth = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.MaxWidth = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.RasterMode = (GlyphRasterMode)99);
    }

    [Fact]
    public void RasterModeRoundTripsThroughNativeAndDefaultsToSdf()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering.text_renderer",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_entity_create",
                "acacia_text_renderer_add",
                "acacia_text_renderer_get",
                "acacia_text_renderer_set",
                "acacia_text_renderer_remove"
            )
        )
            return;

        ulong worldHandle = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, worldHandle);
        try
        {
            Entity entity = NativeMethods.acacia_entity_create();
            TextRenderer renderer = TextRenderer.Add(entity, "8-bit");
            Assert.Equal(GlyphRasterMode.Sdf, renderer.RasterMode);

            renderer.RasterMode = GlyphRasterMode.Pixel;
            Assert.Equal(GlyphRasterMode.Pixel, renderer.RasterMode);

            renderer.RasterMode = GlyphRasterMode.Smooth;
            Assert.Equal(GlyphRasterMode.Smooth, renderer.RasterMode);

            TextRenderer.Remove(entity);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(worldHandle));
        }
    }
}
