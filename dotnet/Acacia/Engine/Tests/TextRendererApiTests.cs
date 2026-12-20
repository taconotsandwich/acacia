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
    }
}
