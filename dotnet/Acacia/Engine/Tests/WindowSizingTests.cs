using System.Numerics;
using Acacia.Engine.Window;
using Xunit;

namespace Acacia.Engine.Tests;

public class WindowSizingTests
{
    [Theory]
    [InlineData(1600, 900, 2.0, 800f, 450f)]
    [InlineData(1001, 751, 1.25, 800.8f, 600.8f)]
    [InlineData(800, 600, 1.0, 800f, 600f)]
    public void LogicalSizePreservesPointsAndFractionalDimensions(
        int width,
        int height,
        double scale,
        float expectedWidth,
        float expectedHeight
    )
    {
        Assert.Equal(
            new Vector2(expectedWidth, expectedHeight),
            Window.Window.ToLogicalSize(new WindowSize(width, height), scale)
        );
    }

    [Theory]
    [InlineData(0.0)]
    [InlineData(-1.0)]
    [InlineData(double.NaN)]
    [InlineData(double.PositiveInfinity)]
    [InlineData(double.Epsilon)]
    [InlineData(double.MaxValue)]
    public void LogicalSizeRejectsInvalidScale(double scale)
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => Window.Window.ToLogicalSize(new WindowSize(800, 600), scale));
    }
}
