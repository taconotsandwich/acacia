using Acacia.Engine.Mathematics;
using Acacia.Engine.Window;
using Xunit;

namespace Acacia.Engine.Tests;

public class WindowNativeTests
{
    private static readonly string[] GeometryExports =
    [
        "acacia_test_world_install",
        "acacia_test_world_uninstall",
        "acacia_window_is_maximized_by_id",
        "acacia_window_set_maximized_by_id",
        "acacia_window_get_min_size_by_id",
        "acacia_window_set_min_size_by_id",
        "acacia_window_get_position_by_id",
        "acacia_window_set_position_by_id",
        "acacia_error_get_last",
        "acacia_error_clear",
    ];

    [Fact]
    public void GeometryWritesShowInTheReadsThatFollow()
    {
        if (!NativeFfiFixture.IsAvailable("window.geometry", GeometryExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            var main = Window.Window.Main;
            Assert.False(main.Maximized);
            Assert.Null(main.MinSize);
            Assert.Null(main.Position);

            main.Maximized = true;
            main.MinSize = new WindowSize(640, 360);
            main.SetPosition(new Vector2Int(-20, 48));

            Assert.True(main.Maximized);
            Assert.Equal(new WindowSize(640, 360), main.MinSize);
            Assert.Equal(new Vector2Int(-20, 48), main.Position);
            main.MinSize = null;
            Assert.Null(main.MinSize);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void AttentionIsAskedOfAKnownWindow()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "window.attention",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_window_request_attention_by_id",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Window.Window.Main.RequestAttention();
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void AWindowNothingWasDroppedOnReadsNoFiles()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "window.dropped-files",
                "acacia_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_window_get_dropped_file_count_by_id",
                "acacia_window_get_dropped_file_by_id",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Empty(Window.Window.Main.DroppedFiles);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
