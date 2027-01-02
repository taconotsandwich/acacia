using System.Numerics;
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
        Assert.Throws<InvalidEntityException>(() => dead.Clock = new ClockId("ui"));
        Assert.Throws<InvalidEntityException>(() => dead.Clock = null);
    }

    [Fact]
    public void IntegerScale_RejectsDeadEntitiesAndRoundTripsThroughNativeCanvas()
    {
        var property = typeof(UICanvas).GetProperty(nameof(UICanvas.IntegerScale))!;
        Assert.Equal(typeof(bool), property.PropertyType);
        Assert.True(property.CanRead);
        Assert.True(property.CanWrite);

        var dead = new UICanvas(default);
        Assert.Throws<InvalidEntityException>(() => dead.IntegerScale);
        Assert.Throws<InvalidEntityException>(() => dead.IntegerScale = true);

        if (
            !NativeFfiFixture.IsAvailable(
                "UI canvas integer scale",
                "acacia_test_world_install",
                "acacia_entity_create",
                "acacia_ui_canvas_add",
                "acacia_ui_canvas_get",
                "acacia_ui_canvas_set"
            )
        )
        {
            return;
        }
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var entity = NativeMethods.acacia_entity_create();
            var canvas = UICanvas.Add(
                entity,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ScaleWithScreenSize,
                new Vector2(320f, 180f),
                CanvasScreenMatchMode.Expand,
                0.5f
            );
            Assert.False(canvas.IntegerScale);

            canvas.IntegerScale = true;
            Assert.True(canvas.IntegerScale);

            canvas.IntegerScale = false;
            Assert.False(canvas.IntegerScale);
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void FrameMode_RejectsDeadEntitiesUndefinedValuesAndRoundTripsThroughNativeCanvas()
    {
        var property = typeof(UICanvas).GetProperty(nameof(UICanvas.FrameMode))!;
        Assert.Equal(typeof(CanvasFrameMode), property.PropertyType);
        Assert.True(property.CanRead);
        Assert.True(property.CanWrite);

        var dead = new UICanvas(default);
        Assert.Throws<InvalidEntityException>(() => dead.FrameMode);
        Assert.Throws<InvalidEntityException>(() => dead.FrameMode = CanvasFrameMode.CameraFrame);
        Assert.Throws<ArgumentOutOfRangeException>(() => dead.FrameMode = (CanvasFrameMode)255);

        if (
            !NativeFfiFixture.IsAvailable(
                "UI canvas frame mode",
                "acacia_test_world_install",
                "acacia_entity_create",
                "acacia_ui_canvas_add",
                "acacia_ui_canvas_get",
                "acacia_ui_canvas_set"
            )
        )
        {
            return;
        }
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var entity = NativeMethods.acacia_entity_create();
            var canvas = UICanvas.Add(
                entity,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ScaleWithScreenSize,
                new Vector2(320f, 180f),
                CanvasScreenMatchMode.Expand,
                0.5f
            );
            Assert.Equal(CanvasFrameMode.Window, canvas.FrameMode);

            canvas.FrameMode = CanvasFrameMode.CameraFrame;
            Assert.Equal(CanvasFrameMode.CameraFrame, canvas.FrameMode);

            canvas.FrameMode = CanvasFrameMode.Window;
            Assert.Equal(CanvasFrameMode.Window, canvas.FrameMode);
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
