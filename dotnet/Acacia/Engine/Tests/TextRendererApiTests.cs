using Acacia.Editor.Testing;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class TextRendererApiTests
{
    [Theory]
    [InlineData(0f)]
    [InlineData(-1f)]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    public void WorldSizingRejectsInvalidValuesBeforeNativeAccess(float invalid)
    {
        var renderer = new TextRenderer(default);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.FontSize = invalid);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.PixelsPerUnit = invalid);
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
    public void AuthoredRendererRoundTripsEveryPropertyThroughNativeAndDefaultsToSdf()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering.text_renderer",
                "acacia_script_harness_install",
                "acacia_script_harness_uninstall",
                "acacia_script_harness_add_component",
                "acacia_node_create_with_dimension",
                "acacia_text_renderer_get",
                "acacia_text_renderer_set",
                "acacia_text_renderer_text_read",
                "acacia_text_renderer_text_set"
            )
        )
            return;

        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D2);
        Assert.Throws<InvalidOperationException>(() => TextRenderer.Of(node.Inner));

        TextRenderer renderer = harness.AddComponent<TextRenderer>(node);
        Assert.Same(renderer, TextRenderer.Of(node.Inner));
        Assert.Equal(string.Empty, renderer.Text);
        Assert.Equal(AssetRef<FontAsset>.Empty, renderer.Font);
        Assert.Equal(24f, renderer.FontSize);
        Assert.Equal(100f, renderer.PixelsPerUnit);
        Assert.Equal(Color.White, renderer.Color);
        Assert.Equal(new SortLayer(1), renderer.SortLayer);
        Assert.Equal(new SortOrder(0), renderer.SortOrder);
        Assert.True(renderer.Visible);
        Assert.Equal(GlyphRasterMode.Sdf, renderer.RasterMode);

        AssetRef<FontAsset> font = AssetRef<FontAsset>.From(Guid.NewGuid());
        var color = new Color(0.25f, 0.5f, 0.75f, 0.5f);
        renderer.Text = "8-bit";
        renderer.Font = font;
        renderer.FontSize = 32f;
        renderer.PixelsPerUnit = 16f;
        renderer.Color = color;
        renderer.SortLayer = new SortLayer(3);
        renderer.SortOrder = new SortOrder(-4);
        renderer.Visible = false;

        Assert.Equal("8-bit", renderer.Text);
        Assert.Equal(font, renderer.Font);
        Assert.Equal(32f, renderer.FontSize);
        Assert.Equal(16f, renderer.PixelsPerUnit);
        Assert.Equal(color, renderer.Color);
        Assert.Equal(new SortLayer(3), renderer.SortLayer);
        Assert.Equal(new SortOrder(-4), renderer.SortOrder);
        Assert.False(renderer.Visible);

        renderer.RasterMode = GlyphRasterMode.Pixel;
        Assert.Equal(GlyphRasterMode.Pixel, renderer.RasterMode);

        renderer.RasterMode = GlyphRasterMode.Smooth;
        Assert.Equal(GlyphRasterMode.Smooth, renderer.RasterMode);
    }
}
