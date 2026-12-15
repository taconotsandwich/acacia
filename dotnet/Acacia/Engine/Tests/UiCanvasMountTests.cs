using Acacia.Engine.UI;

using Xunit;

namespace Acacia.Engine.Tests;

public class UiCanvasMountTests
{
    [Fact]
    public void Mount_IsAnOptionalHostAndElementThatScriptsReadAndWrite()
    {
        var property = typeof(UiCanvas).GetProperty(nameof(UiCanvas.Mount))!;
        Assert.Equal(typeof(UiCanvasMount?), property.PropertyType);
        Assert.True(property.CanRead);
        Assert.True(property.CanWrite);

        var host = new EntityRef(new Entity { Bits = 0x0000000100000002UL });
        var mount = new UiCanvasMount(host, new UiElementId(4, 2));
        Assert.Equal(host, mount.Host);
        Assert.Equal(new UiElementId(4, 2), mount.Element);
    }

    [Fact]
    public void Mount_RejectsNoElementAndDeadEntitiesBeforeNativeCall()
    {
        var canvas = new UiCanvas(default);
        var host = new EntityRef(new Entity { Bits = 0x0000000100000002UL });

        Assert.Throws<ArgumentException>(
            () => canvas.Mount = new UiCanvasMount(host, UiElementId.None));
        Assert.Throws<InvalidEntityException>(
            () => canvas.Mount = new UiCanvasMount(default, new UiElementId(1, 1)));
        Assert.Throws<InvalidEntityException>(() => canvas.Mount = null);
        Assert.Throws<InvalidEntityException>(() => canvas.Mount);
    }

    [Fact]
    public void Clock_RejectsDeadEntitiesBeforeNativeCall()
    {
        var dead = new UiCanvas(default);
        Assert.Throws<InvalidEntityException>(() => dead.Clock);
        Assert.Throws<InvalidEntityException>(() => dead.EffectiveClock);
        Assert.Throws<InvalidEntityException>(() => dead.Clock = "ui");
        Assert.Throws<InvalidEntityException>(() => dead.Clock = null);
    }
}
