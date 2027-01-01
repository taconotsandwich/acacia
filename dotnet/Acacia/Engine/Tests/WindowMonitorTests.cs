using Acacia.Engine.Mathematics;
using Acacia.Engine.Window;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("ContinuationScheduler")]
public class WindowMonitorTests : IDisposable
{
    private static readonly string[] MonitorExports =
    [
        "acacia_test_world_install",
        "acacia_test_world_uninstall",
        "acacia_window_monitors_get_generation",
        "acacia_window_monitors_count",
        "acacia_window_monitors_get",
        "acacia_window_monitors_get_name",
        "acacia_window_monitors_get_video_mode",
        "acacia_window_get_monitor_by_id",
        "acacia_window_set_monitor_by_id",
        "acacia_window_get_video_mode_by_id",
        "acacia_window_set_video_mode_by_id",
        "acacia_window_get_mode_by_id",
        "acacia_window_set_mode_by_id",
        "acacia_error_get_last",
        "acacia_error_clear",
    ];

    public WindowMonitorTests()
    {
        Events.ClearForTests();
    }

    public void Dispose()
    {
        Events.ClearForTests();
    }

    [Fact]
    public void ANativeMonitorDecodesWithItsNameAndVideoModes()
    {
        VideoMode[] modes = [new(1920, 1080, 60_000), new(2560, 1440, 143_856)];
        var native = new FfiMonitorInfo
        {
            ScaleFactor = 1.5,
            PositionX = -2560,
            PositionY = 120,
            Width = 2560,
            Height = 1440,
            RefreshRateMillihertz = 143_856,
            VideoModeCount = 2,
            HasPosition = 1,
            IsPrimary = 1,
        };

        MonitorInfo monitor = Monitors.Decode(native, "DP-1", modes);

        Assert.Equal("DP-1", monitor.Name);
        Assert.Equal(new Vector2Int(-2560, 120), monitor.Position);
        Assert.Equal(2560, monitor.Width);
        Assert.Equal(1440, monitor.Height);
        Assert.Equal(1.5, monitor.ScaleFactor);
        Assert.Equal(143_856, monitor.RefreshRateMillihertz);
        Assert.True(monitor.IsPrimary);
        Assert.Equal(modes, monitor.VideoModes);
    }

    [Fact]
    public void AMonitorThePlatformKeepsToItselfDecodesWithoutPositionOrRefreshRate()
    {
        var native = new FfiMonitorInfo
        {
            ScaleFactor = 2.0,
            PositionX = 9,
            PositionY = 9,
            Width = 3840,
            Height = 2160,
        };

        MonitorInfo monitor = Monitors.Decode(native, "eDP-1", []);

        Assert.Null(monitor.Position);
        Assert.Null(monitor.RefreshRateMillihertz);
        Assert.False(monitor.IsPrimary);
        Assert.Empty(monitor.VideoModes);
    }

    [Fact]
    public void ANativeFlagThatIsNoBooleanIsRefused()
    {
        Assert.Throws<InvalidOperationException>(() =>
            Monitors.Decode(new FfiMonitorInfo { HasPosition = 2 }, "DP-1", [])
        );
        Assert.Throws<InvalidOperationException>(() =>
            Monitors.Decode(new FfiMonitorInfo { IsPrimary = 255 }, "DP-1", [])
        );
    }

    [Fact]
    public void MonitorsAreEqualWhenTheirVideoModesAre()
    {
        MonitorInfo Monitor(params VideoMode[] modes) =>
            new("DP-1", new Vector2Int(0, 0), 1920, 1080, 1.0, 60_000, true, modes);

        Assert.Equal(Monitor(new VideoMode(1920, 1080, 60_000)), Monitor(new VideoMode(1920, 1080, 60_000)));
        Assert.Equal(
            Monitor(new VideoMode(1920, 1080, 60_000)).GetHashCode(),
            Monitor(new VideoMode(1920, 1080, 60_000)).GetHashCode()
        );
        Assert.NotEqual(Monitor(new VideoMode(1920, 1080, 60_000)), Monitor(new VideoMode(1920, 1080, 59_940)));
        Assert.NotEqual(Monitor(new VideoMode(1920, 1080, 60_000)), Monitor());
        Assert.NotEqual(Monitor(), Monitor() with { Name = "DP-2" });
        Assert.NotEqual(Monitor(), Monitor() with { Position = null });
        Assert.NotEqual(Monitor(), Monitor() with { IsPrimary = false });
        Assert.Equal(default(MonitorInfo), default(MonitorInfo));
        Assert.NotEqual(default(MonitorInfo), Monitor());
    }

    [Fact]
    public void AChangedMonitorListReachesScriptsWithItsGeneration()
    {
        EngineEventDispatcher.DispatchBatch(
            [
                new FfiEngineEvent
                {
                    EventId = EngineEventId.MonitorsChanged,
                    Phase = (byte)EngineEventPhase.Update,
                    U64Aux = 3,
                },
            ],
            ReadOnlySpan<byte>.Empty
        );

        Events.Swap();

        var changes = Events.Read<MonitorsChangedEvent>();
        Assert.Equal(1, changes.Count);
        Assert.Equal(3ul, changes[0].Generation);
    }

    [Fact]
    public void AChoiceMadeBeforeThePlatformReportsItsMonitorsIsKept()
    {
        if (!NativeFfiFixture.IsAvailable("window.monitors", MonitorExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal(0ul, Monitors.Generation);
            Assert.Empty(Monitors.List());
            Assert.Null(Monitors.Primary);
            Assert.Null(Monitors.Find("DP-1"));

            var main = Window.Window.Main;
            Assert.Null(main.Monitor);
            Assert.Null(main.VideoMode);

            main.SetMonitor("DP-1");
            main.SetVideoMode(new VideoMode(1920, 1080, 60_000));

            Assert.Equal("DP-1", main.Monitor);
            Assert.Equal(new VideoMode(1920, 1080, 60_000), main.VideoMode);
            Assert.Equal(WindowMode.Exclusive, main.Mode);

            main.Mode = WindowMode.Borderless;
            Assert.Null(main.VideoMode);
            Assert.Equal("DP-1", main.Monitor);

            var empty = Assert.Throws<WindowException>(() => main.SetVideoMode(new VideoMode(0, 1080, 60_000)));
            Assert.Equal(WindowError.EmptySize, empty.Error);
            Assert.Throws<ArgumentException>(() => main.SetMonitor(" "));
            Assert.Throws<ArgumentNullException>(() => main.SetMonitor(null!));
            Assert.Throws<ArgumentException>(() => Monitors.Find(""));
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
