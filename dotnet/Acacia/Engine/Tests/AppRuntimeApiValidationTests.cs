using Acacia.Engine.Window;
using Xunit;

namespace Acacia.Engine.Tests;

public class AppRuntimeApiValidationTests
{
    [Fact]
    public void TimeScale_RejectsInvalidValuesBeforeNativeCall()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Time.TimeScale = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => Time.TimeScale = -0.01f);
    }

    [Fact]
    public void TimeClocks_RefuseWhatNoClockAllowsBeforeNativeCall()
    {
        var cutscene = new ClockId("cutscene");
        Assert.Throws<ArgumentOutOfRangeException>(() => Time.SetClockScale(cutscene, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => Time.SetClockScale(cutscene, -0.1f));
        foreach (ClockId builtin in new[] { ClockId.Game, ClockId.Real })
        {
            ClockException kept = Assert.Throws<ClockException>(() => Time.RemoveClock(builtin));
            Assert.Equal(ClockError.CannotRemoveBuiltin, kept.Error);
            Assert.Equal(builtin, kept.Clock);
        }
        Assert.Equal(
            ClockError.ImmutableClock,
            Assert.Throws<ClockException>(() => Time.SetClockScale(ClockId.Real, 2f)).Error
        );
        Assert.Equal(
            ClockError.ImmutableClock,
            Assert.Throws<ClockException>(() => Time.SetClockPaused(ClockId.Real, true)).Error
        );
    }

    [Fact]
    public void Window_RejectsInvalidManagedInputsBeforeNativeCall()
    {
        Assert.Throws<ArgumentNullException>(() => Window.Window.Main.Title = null!);
        Assert.Throws<ArgumentException>(() => Window.Window.Main.Title = "");
        Assert.Throws<ArgumentException>(() => Window.Window.Main.Title = " ");
        Assert.Throws<ArgumentOutOfRangeException>(() => Window.Window.Main.Width = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => Window.Window.Main.Height = -1);
    }

    [Fact]
    public void WindowDescriptor_RejectsInvalidManagedInputsBeforeNativeCall()
    {
        var descriptor = new WindowDescriptor();

        Assert.Throws<ArgumentNullException>(() => descriptor.Title = null!);
        Assert.Throws<ArgumentException>(() => descriptor.Title = "");
        Assert.Throws<ArgumentException>(() => descriptor.Title = " ");
        Assert.Throws<ArgumentOutOfRangeException>(() => descriptor.Size = new WindowSize(0, 720));
        Assert.Throws<ArgumentOutOfRangeException>(() => descriptor.Mode = (WindowMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => descriptor.PresentMode = (PresentMode)4);
        Assert.Throws<ArgumentOutOfRangeException>(() => descriptor.CursorLockMode = (CursorLockMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => descriptor.Theme = (WindowTheme)3);
    }

    [Fact]
    public void WindowId_PrimaryIsStable()
    {
        Assert.Equal(0UL, WindowId.Primary.Value);
        Assert.True(WindowId.Primary == new WindowId(0));
        Assert.False(WindowId.Primary == new WindowId(1));
        Assert.Equal(WindowId.Primary, default);
    }
}
