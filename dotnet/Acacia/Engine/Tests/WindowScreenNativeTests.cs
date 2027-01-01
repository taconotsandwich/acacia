#nullable enable
using Acacia.Engine.Mathematics;
using Acacia.Engine.Window;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("ContinuationScheduler")]
public sealed class WindowScreenNativeTests
{
    private const byte OrientationUnreported = 255;

    private static readonly string[] ScreenExports =
    [
        "acacia_test_world_install",
        "acacia_test_world_uninstall",
        "acacia_test_window_backend_install",
        "acacia_test_window_backend_report_screen",
        "acacia_test_window_backend_serve_allowed_orientations",
        "acacia_window_get_safe_area_by_id",
        "acacia_window_get_display_cutouts_by_id",
        "acacia_window_get_orientation_by_id",
        "acacia_window_get_allowed_orientations_by_id",
        "acacia_window_set_allowed_orientations_by_id",
        "acacia_window_set_size_by_id",
        "acacia_error_get_last",
        "acacia_error_clear",
    ];

    [Fact]
    public void DesktopWindowReadsDefinedValuesAndItsShapeAsItsOrientation()
    {
        if (!NativeFfiFixture.IsAvailable("window.screen.desktop-defaults", ScreenExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            var main = Window.Window.Main;

            Assert.Equal(WindowSafeArea.None, main.SafeArea);
            Assert.Equal(new WindowSafeArea(0f, 0f, 0f, 0f), WindowSafeArea.None);
            Assert.Empty(main.DisplayCutouts);
            Assert.Equal(ScreenOrientations.All, main.AllowedOrientations);

            main.Size = new WindowSize(1280, 720);
            Assert.Equal(ScreenOrientation.LandscapeLeft, main.Orientation);
            main.Size = new WindowSize(600, 600);
            Assert.Equal(ScreenOrientation.LandscapeLeft, main.Orientation);
            main.Size = new WindowSize(600, 800);
            Assert.Equal(ScreenOrientation.Portrait, main.Orientation);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void ReportedSafeAreaCutoutsAndOrientationFollowARotation()
    {
        if (!NativeFfiFixture.IsAvailable("window.screen.reported", ScreenExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            var main = Window.Window.Main;

            Report(
                main,
                new WindowSafeArea(96f, 0f, 48f, 12f),
                [new Rect(480f, 0f, 120f, 96f), new Rect(0f, 900f, 40f, 200f)],
                (byte)ScreenOrientation.PortraitUpsideDown
            );
            Assert.Equal(new WindowSafeArea(96f, 0f, 48f, 12f), main.SafeArea);
            Assert.Equal(new[] { new Rect(480f, 0f, 120f, 96f), new Rect(0f, 900f, 40f, 200f) }, main.DisplayCutouts);
            Assert.Equal(ScreenOrientation.PortraitUpsideDown, main.Orientation);

            Report(
                main,
                new WindowSafeArea(0f, 48f, 0f, 96f),
                [new Rect(0f, 480f, 96f, 120f)],
                (byte)ScreenOrientation.LandscapeRight
            );
            Assert.Equal(new WindowSafeArea(0f, 48f, 0f, 96f), main.SafeArea);
            Assert.Equal(new[] { new Rect(0f, 480f, 96f, 120f) }, main.DisplayCutouts);
            Assert.Equal(ScreenOrientation.LandscapeRight, main.Orientation);

            Report(main, WindowSafeArea.None, [], OrientationUnreported);
            Assert.Equal(WindowSafeArea.None, main.SafeArea);
            Assert.Empty(main.DisplayCutouts);
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    [Fact]
    public void AllowedOrientationsReportAppliedStateAndNeverThrowWhenUnsupported()
    {
        if (!NativeFfiFixture.IsAvailable("window.screen.allowed-orientations", ScreenExports))
            return;

        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_window_backend_install());
            var main = Window.Window.Main;
            var landscape = ScreenOrientations.LandscapeLeft | ScreenOrientations.LandscapeRight;

            main.AllowedOrientations = landscape;
            Assert.Equal(ScreenOrientations.All, main.AllowedOrientations);
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_allowed_orientations(1));
            Assert.Equal(landscape, main.AllowedOrientations);

            main.AllowedOrientations = ScreenOrientations.Portrait;
            Assert.Equal(1, NativeTestFixtures.acacia_test_window_backend_serve_allowed_orientations(0));
            Assert.Equal(ScreenOrientations.All, main.AllowedOrientations);

            var empty = Assert.Throws<WindowException>(() =>
            {
                main.AllowedOrientations = ScreenOrientations.None;
            });
            Assert.Contains("at least one orientation", empty.Message);
            Assert.Equal(WindowError.EmptyOrientations, empty.Error);
            Assert.Throws<ArgumentOutOfRangeException>(() =>
            {
                main.AllowedOrientations = (ScreenOrientations)16;
            });
            Assert.Equal(0, NativeTestFixtures.acacia_test_window_backend_serve_allowed_orientations(1));
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    private static unsafe void Report(Window.Window window, WindowSafeArea safeArea, Rect[] cutouts, byte orientation)
    {
        var area = new FfiWindowSafeArea
        {
            Top = safeArea.Top,
            Right = safeArea.Right,
            Bottom = safeArea.Bottom,
            Left = safeArea.Left,
        };
        var ffiCutouts = new FfiWindowDisplayCutout[cutouts.Length];
        for (int i = 0; i < cutouts.Length; i++)
        {
            ffiCutouts[i] = new FfiWindowDisplayCutout
            {
                X = cutouts[i].X,
                Y = cutouts[i].Y,
                Width = cutouts[i].Width,
                Height = cutouts[i].Height,
            };
        }
        fixed (FfiWindowDisplayCutout* ptr = ffiCutouts)
        {
            Assert.Equal(
                (byte)1,
                NativeTestFixtures.acacia_test_window_backend_report_screen(
                    window.Id.Value,
                    (IntPtr)(&area),
                    (IntPtr)ptr,
                    ffiCutouts.Length,
                    orientation
                )
            );
        }
    }
}
