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
}
