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
            nameof(UICanvas.ShowImage), [typeof(UiElementId), typeof(RenderTexture)])!;
        Assert.Equal(typeof(void), show.ReturnType);
        var showTexture = typeof(UICanvas).GetMethod(
            nameof(UICanvas.ShowImage), [typeof(UiElementId), typeof(Texture)])!;
        Assert.Equal(typeof(void), showTexture.ReturnType);
        var clear = typeof(UICanvas).GetMethod(nameof(UICanvas.ClearImage), [typeof(UiElementId)])!;
        Assert.Equal(typeof(void), clear.ReturnType);
    }

    [Fact]
    public void ShowImage_RejectsNoElementNoTextureAndDeadCanvasesBeforeNativeCall()
    {
        var canvas = new UICanvas(default);
        var texture = RenderTexture.WrapBorrowed(1);

        Assert.Throws<ArgumentException>(() => canvas.ShowImage(UiElementId.None, texture));
        Assert.Throws<ArgumentNullException>(
            () => canvas.ShowImage(new UiElementId(1, 1), (RenderTexture)null!));
        Assert.Throws<InvalidEntityException>(() => canvas.ShowImage(new UiElementId(1, 1), texture));
        Assert.Throws<ArgumentException>(() => canvas.ClearImage(UiElementId.None));
        Assert.Throws<InvalidEntityException>(() => canvas.ClearImage(new UiElementId(1, 1)));
    }

    [Fact]
    public void ShowImage_OfATexture_RejectsNoElementNoTextureAndDeadCanvasesBeforeNativeCall()
    {
        var canvas = new UICanvas(default);
        var texture = Texture.WrapBorrowed(1);

        Assert.Throws<ArgumentException>(() => canvas.ShowImage(UiElementId.None, texture));
        Assert.Throws<ArgumentNullException>(
            () => canvas.ShowImage(new UiElementId(1, 1), (Texture)null!));
        Assert.Throws<InvalidEntityException>(() => canvas.ShowImage(new UiElementId(1, 1), texture));
        texture.Dispose();
        Assert.Throws<ObjectDisposedException>(() => canvas.ShowImage(new UiElementId(1, 1), texture));
    }
}
