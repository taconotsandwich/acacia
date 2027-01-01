using Acacia.Engine.Mathematics;
using static Acacia.Engine.Window.WindowException;

namespace Acacia.Engine.Window;

public sealed partial class Window
{
    /// <summary>
    /// How far in from each edge the platform leaves the window free to draw, in physical pixels: what a notch, a
    /// rounded corner, a home indicator or a system bar covers lies outside it. A window nothing is drawn over, which
    /// is every desktop and web window, reads <see cref="WindowSafeArea.None"/>.
    /// </summary>
    public unsafe WindowSafeArea SafeArea
    {
        get
        {
            FfiWindowSafeArea area = default;
            ThrowIfFailed(
                NativeMethods.acacia_window_get_safe_area_by_id(Id.Value, (IntPtr)(&area)),
                "failed to read window safe area"
            );
            return new WindowSafeArea(area.Top, area.Right, area.Bottom, area.Left);
        }
    }

    /// <summary>
    /// The parts of the window the display cannot show, a camera hole or a notch among them, as rectangles in
    /// physical pixels from the window's top-left corner. Android reports them. iOS has no call that names them and
    /// reads an empty list, so lay out by <see cref="SafeArea"/> there; a desktop or web window has none.
    /// </summary>
    public unsafe IReadOnlyList<Rect> DisplayCutouts
    {
        get
        {
            uint count = 0;
            ThrowIfFailed(
                NativeMethods.acacia_window_get_display_cutouts_by_id(Id.Value, IntPtr.Zero, 0, (IntPtr)(&count)),
                "failed to read window display cutouts"
            );
            if (count == 0)
                return Array.Empty<Rect>();

            var cutouts = new FfiWindowDisplayCutout[count];
            uint written = 0;
            fixed (FfiWindowDisplayCutout* ptr = cutouts)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_window_get_display_cutouts_by_id(
                        Id.Value,
                        (IntPtr)ptr,
                        (uint)cutouts.Length,
                        (IntPtr)(&written)
                    ),
                    "failed to read window display cutouts"
                );
            }
            if (written != count)
                throw new InvalidOperationException("Native window display cutout buffer contract was violated.");

            var rects = new Rect[cutouts.Length];
            for (int i = 0; i < cutouts.Length; i++)
                rects[i] = new Rect(cutouts[i].X, cutouts[i].Y, cutouts[i].Width, cutouts[i].Height);
            return rects;
        }
    }

    /// <summary>
    /// How the window's screen is turned. On desktop and web, where no screen turns, it follows the window's shape:
    /// <see cref="ScreenOrientation.LandscapeLeft"/> when the window is at least as wide as it is tall,
    /// <see cref="ScreenOrientation.Portrait"/> otherwise.
    /// </summary>
    public unsafe ScreenOrientation Orientation
    {
        get
        {
            byte value = 0;
            ThrowIfFailed(
                NativeMethods.acacia_window_get_orientation_by_id(Id.Value, (IntPtr)(&value)),
                "failed to read window orientation"
            );
            var orientation = (ScreenOrientation)value;
            EnumGuards.ThrowIfUndefined(orientation, nameof(Orientation));
            return orientation;
        }
    }

    /// <summary>
    /// The orientations the window's screen may turn to. Reading it reports what the platform applied, so it stays
    /// <see cref="ScreenOrientations.All"/> on platforms that cannot hold a screen to an orientation, as desktop and
    /// web cannot, and a phone that widens a set it cannot hold exactly reads the wider one. Setting it never throws
    /// because the platform lacks support; <see cref="ScreenOrientations.None"/> is refused on every platform.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">The value holds a bit that names no orientation.</exception>
    /// <exception cref="InvalidOperationException">The value is <see cref="ScreenOrientations.None"/>.</exception>
    public unsafe ScreenOrientations AllowedOrientations
    {
        get
        {
            byte mask = 0;
            ThrowIfFailed(
                NativeMethods.acacia_window_get_allowed_orientations_by_id(Id.Value, (IntPtr)(&mask)),
                "failed to read window allowed orientations"
            );
            if ((mask & ~(byte)ScreenOrientations.All) != 0)
                throw new InvalidOperationException(
                    $"{nameof(AllowedOrientations)} returned invalid native orientations {mask}."
                );
            return (ScreenOrientations)mask;
        }
        set
        {
            if ((value & ~ScreenOrientations.All) != 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "Unknown screen orientations.");
            ThrowIfFailed(
                NativeMethods.acacia_window_set_allowed_orientations_by_id(Id.Value, (byte)value),
                "failed to set window allowed orientations"
            );
        }
    }
}
