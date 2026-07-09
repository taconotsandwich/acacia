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
    public void Window_RejectsInvalidManagedInputsBeforeNativeCall()
    {
        Assert.Throws<ArgumentNullException>(() => Window.Main.Title = null!);
        Assert.Throws<ArgumentException>(() => Window.Main.Title = "");
        Assert.Throws<ArgumentException>(() => Window.Main.Title = " ");
        Assert.Throws<ArgumentOutOfRangeException>(() => Window.Main.Width = 0);
        Assert.Throws<ArgumentOutOfRangeException>(() => Window.Main.Height = -1);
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
        Assert.Throws<ArgumentOutOfRangeException>(() => descriptor.CursorLockMode = (CursorLockMode)255);
    }

    [Fact]
    public void WindowId_PrimaryIsStable()
    {
        Assert.Equal(0UL, WindowId.Primary.Value);
        Assert.True(WindowId.Primary == new WindowId(0));
        Assert.False(WindowId.Primary == new WindowId(1));
    }
}
