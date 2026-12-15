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

        var host = new EntityRef(new Entity { Bits = 0x0000000100000002UL });
        var mount = new UICanvasMount(host, new UIElementId(4, 2));
        Assert.Equal(host, mount.Host);
        Assert.Equal(new UIElementId(4, 2), mount.Element);
    }

    [Fact]
    public void Mount_RejectsNoElementAndDeadEntitiesBeforeNativeCall()
    {
        var canvas = new UICanvas(default);
        var host = new EntityRef(new Entity { Bits = 0x0000000100000002UL });

        Assert.Throws<ArgumentException>(
            () => canvas.Mount = new UICanvasMount(host, UIElementId.None));
        Assert.Throws<InvalidEntityException>(
            () => canvas.Mount = new UICanvasMount(default, new UIElementId(1, 1)));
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
