using Acacia.Engine.Rendering;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UICanvasImageTests
{
    [Fact]
    public void ShowImage_AndClearImage_TakeAnElementOfTheCanvas()
    {
        var show = typeof(UICanvas).GetMethod(
            nameof(UICanvas.ShowImage),
            [typeof(UIElementId), typeof(RenderTexture)]
        )!;
        Assert.Equal(typeof(void), show.ReturnType);
        var showTexture = typeof(UICanvas).GetMethod(
            nameof(UICanvas.ShowImage),
            [typeof(UIElementId), typeof(RuntimeTexture)]
        )!;
        Assert.Equal(typeof(void), showTexture.ReturnType);
        var clear = typeof(UICanvas).GetMethod(nameof(UICanvas.ClearImage), [typeof(UIElementId)])!;
        Assert.Equal(typeof(void), clear.ReturnType);
    }

    [Fact]
    public void ShowImage_RejectsNoElementNoTextureAndDeadCanvasesBeforeNativeCall()
    {
        var canvas = new UICanvas(default);
        var texture = RenderTexture.WrapBorrowed(1);

        Assert.Throws<ArgumentException>(() => canvas.ShowImage(UIElementId.None, texture));
        Assert.Throws<ArgumentNullException>(() => canvas.ShowImage(new UIElementId(1, 1), (RenderTexture)null!));
        Assert.Throws<InvalidEntityException>(() => canvas.ShowImage(new UIElementId(1, 1), texture));
        Assert.Throws<ArgumentException>(() => canvas.ClearImage(UIElementId.None));
        Assert.Throws<InvalidEntityException>(() => canvas.ClearImage(new UIElementId(1, 1)));
    }

    [Fact]
    public void ShowImage_OfATexture_RejectsNoElementNoTextureAndDeadCanvasesBeforeNativeCall()
    {
        var canvas = new UICanvas(default);
        var texture = RuntimeTexture.WrapBorrowed(1);

        Assert.Throws<ArgumentException>(() => canvas.ShowImage(UIElementId.None, texture));
        Assert.Throws<ArgumentNullException>(() => canvas.ShowImage(new UIElementId(1, 1), (RuntimeTexture)null!));
        Assert.Throws<InvalidEntityException>(() => canvas.ShowImage(new UIElementId(1, 1), texture));
        texture.Dispose();
        Assert.Throws<ObjectDisposedException>(() => canvas.ShowImage(new UIElementId(1, 1), texture));
    }
}
