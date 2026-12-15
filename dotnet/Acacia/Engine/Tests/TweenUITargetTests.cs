using System.Numerics;
using Acacia.Engine.Tweening;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenUITargetTests
{
    [Fact]
    public void CanvasClockDefaultsBySpaceAndSupportsOverrideAndReset()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "UI canvas clock",
                "acacia_test_world_install",
                "acacia_entity_create",
                "acacia_ui_canvas_add"
            )
        )
        {
            return;
        }
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var entity = new EntityRef(NativeMethods.acacia_entity_create());
            var ui = UICanvas.Add(
                entity,
                Guid.NewGuid(),
                RenderMode.ScreenSpaceOverlay,
                CanvasScaleMode.ConstantPixelSize,
                new Vector2(800, 600),
                CanvasScreenMatchMode.MatchWidthOrHeight,
                0.5f
            );
            Assert.Null(ui.Clock);
            Assert.Equal(Time.RealClock, ui.EffectiveClock);

            ui.Clock = "ui";
            Assert.Equal("ui", ui.Clock);
            Assert.Equal("ui", ui.EffectiveClock);

            Assert.Throws<ArgumentException>(() => ui.Clock = " ui");

            ui.Clock = null;
            Assert.Null(ui.Clock);
            Assert.Equal(Time.RealClock, ui.EffectiveClock);
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
