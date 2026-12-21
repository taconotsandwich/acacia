using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UICanvasMountTests
{
    [Fact]
    public void Mount_IsAnOptionalHostAndElementThatScriptsReadAndWrite()
    {
        var property = typeof(UICanvas).GetProperty(nameof(UICanvas.Mount))!;
        Assert.Equal(typeof(UICanvasMount?), property.PropertyType);
        Assert.True(property.CanRead);
        Assert.True(property.CanWrite);

        var host = new Entity(0x0000000100000002UL);
        var element = new Element(new Entity((2UL << 32) | 4UL));
        var mount = new UICanvasMount(host, element);
        Assert.Equal(host, mount.Host);
        Assert.Equal(element, mount.Element);
        Assert.IsAssignableFrom<Node>(mount.Element);
    }

    [Fact]
    public void Mount_RejectsNoElementAndDeadEntitiesBeforeNativeCall()
    {
        var canvas = new UICanvas(default);
        var host = new Entity(0x0000000100000002UL);
        var validElement = new Element(new Entity((1UL << 32) | 1UL));

        Assert.Throws<ArgumentException>(() => canvas.Mount = new UICanvasMount(host, new Element(default)));
        Assert.Throws<ArgumentException>(() => canvas.Mount = new UICanvasMount(host, null!));
        Assert.Throws<InvalidEntityException>(() => canvas.Mount = new UICanvasMount(default, validElement));
        Assert.Throws<InvalidEntityException>(() => canvas.Mount = null);
        Assert.Throws<InvalidEntityException>(() => canvas.Mount);
    }

    [Fact]
    public void Clock_RejectsDeadEntitiesBeforeNativeCall()
    {
        var dead = new UICanvas(default);
        Assert.Throws<InvalidEntityException>(() => dead.Clock);
        Assert.Throws<InvalidEntityException>(() => dead.EffectiveClock);
        Assert.Throws<InvalidEntityException>(() => dead.Clock = "ui");
        Assert.Throws<InvalidEntityException>(() => dead.Clock = null);
    }
}
