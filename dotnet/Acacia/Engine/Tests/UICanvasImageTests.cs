using Acacia.Engine.Rendering;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UICanvasImageTests
{
    [Fact]
    public void ShowImage_AndClearImage_TakeAnElementOfTheCanvas()
    {
        var show = typeof(UICanvas).GetMethod(nameof(UICanvas.ShowImage), [typeof(Element), typeof(RenderTexture)])!;
        Assert.Equal(typeof(void), show.ReturnType);
        var showTexture = typeof(UICanvas).GetMethod(
            nameof(UICanvas.ShowImage),
            [typeof(Element), typeof(RuntimeTexture)]
        )!;
        Assert.Equal(typeof(void), showTexture.ReturnType);
        var clear = typeof(UICanvas).GetMethod(nameof(UICanvas.ClearImage), [typeof(Element)])!;
        Assert.Equal(typeof(void), clear.ReturnType);
    }

    [Fact]
    public void ShowImage_RejectsNoElementNoTextureAndDeadCanvasesBeforeNativeCall()
    {
        var canvas = new UICanvas(default);
        var texture = RenderTexture.WrapBorrowed(1);
        var empty = new Element(default);
        var valid = new Element(new Entity((1UL << 32) | 1UL));

        Assert.Throws<ArgumentNullException>(() => canvas.ShowImage(null!, texture));
        Assert.Throws<ArgumentException>(() => canvas.ShowImage(empty, texture));
        Assert.Throws<ArgumentNullException>(() => canvas.ShowImage(valid, (RenderTexture)null!));
        Assert.Throws<InvalidEntityException>(() => canvas.ShowImage(valid, texture));
        Assert.Throws<ArgumentNullException>(() => canvas.ClearImage(null!));
        Assert.Throws<ArgumentException>(() => canvas.ClearImage(empty));
        Assert.Throws<InvalidEntityException>(() => canvas.ClearImage(valid));
    }

    [Fact]
    public void ShowImage_OfATexture_RejectsNoElementNoTextureAndDeadCanvasesBeforeNativeCall()
    {
        var canvas = new UICanvas(default);
        var texture = RuntimeTexture.WrapBorrowed(1);
        var empty = new Element(default);
        var valid = new Element(new Entity((1UL << 32) | 1UL));

        Assert.Throws<ArgumentNullException>(() => canvas.ShowImage(null!, texture));
        Assert.Throws<ArgumentException>(() => canvas.ShowImage(empty, texture));
        Assert.Throws<ArgumentNullException>(() => canvas.ShowImage(valid, (RuntimeTexture)null!));
        Assert.Throws<InvalidEntityException>(() => canvas.ShowImage(valid, texture));
        texture.Dispose();
        Assert.Throws<ObjectDisposedException>(() => canvas.ShowImage(valid, texture));
    }
}
