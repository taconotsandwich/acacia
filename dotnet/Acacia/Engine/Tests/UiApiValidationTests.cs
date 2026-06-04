using Xunit;

namespace Acacia.Engine.Tests;

public class UiApiValidationTests
{
    [Fact]
    public void Query_RejectsInvalidSelectorBeforeContextOrFfi()
    {
        Assert.Throws<ArgumentNullException>(() => UI.Query(null!));
        Assert.Throws<ArgumentException>(() => UI.Query(" "));
        Assert.Throws<ArgumentNullException>(() => UI.Query(default, null!));
        Assert.Throws<ArgumentException>(() => UI.Query(default, " "));
        Assert.Throws<InvalidEntityException>(() => UI.Query(default, "#root"));
    }

    [Fact]
    public void Element_RejectsInvalidHandleAndStringsBeforeFfi()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new Element(0));

        var element = new Element(1);
        Assert.Throws<ArgumentNullException>(() => element.TextContent = null!);
        Assert.Throws<ArgumentException>(() => element.SetAttribute("", "value"));
        Assert.Throws<ArgumentNullException>(() => element.SetAttribute("data-id", null!));
        Assert.Throws<ArgumentException>(() => element.GetAttribute(" "));
        Assert.Throws<ArgumentException>(() => element.AddClass(""));
        Assert.Throws<ArgumentException>(() => element.RemoveClass(" "));
        Assert.Throws<ArgumentException>(() => element.HasClass(""));
    }

    [Fact]
    public void ElementStyle_RejectsInvalidPropertiesBeforeFfi()
    {
        var style = new Element(1).Style;

        Assert.Throws<ArgumentException>(() => style.GetProperty(""));
        Assert.Throws<ArgumentException>(() => style.SetProperty(" ", "block"));
        Assert.Throws<ArgumentException>(() => style[" "] = null);
    }

    [Fact]
    public void UICanvas_RejectsInvalidValuesBeforeFfi()
    {
        Assert.Throws<ArgumentException>(
            () => UICanvas.Add(default, Guid.Empty));
        Assert.Throws<ArgumentOutOfRangeException>(
            () => UICanvas.Add(default, Guid.NewGuid(), (RenderMode)99));
        Assert.Throws<InvalidEntityException>(
            () => UICanvas.Add(default, Guid.NewGuid()));
        Assert.Throws<InvalidEntityException>(() => UICanvas.Remove(default));

        var canvas = new UICanvas(default);
        Assert.Throws<ArgumentException>(() => canvas.DocumentId = Guid.Empty);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.Mode = (RenderMode)99);
        Assert.Throws<InvalidEntityException>(() => canvas.TargetCamera = default(EntityRef));
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.PixelsPerUnit = 0f);
        Assert.Throws<ArgumentOutOfRangeException>(() => canvas.WorldSize = default);
    }
}
