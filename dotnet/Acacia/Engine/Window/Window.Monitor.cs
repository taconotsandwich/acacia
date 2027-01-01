using static Acacia.Engine.Window.WindowException;

namespace Acacia.Engine.Window;

public sealed partial class Window
{
    /// <summary>
    /// The <see cref="MonitorInfo.Name"/> of the monitor the window is on, or null where the platform does not say
    /// or has not said yet.
    /// </summary>
    public string? Monitor
    {
        get
        {
            ulong id = Id.Value;
            string name = Monitors.ReadText(
                (buffer, length) => NativeMethods.acacia_window_get_monitor_by_id(id, buffer, length),
                "window monitor"
            );
            return name.Length == 0 ? null : name;
        }
    }

    /// <summary>
    /// Moves the window to the monitor listed as <paramref name="name"/>: a fullscreen window covers it, any other is
    /// centred on it. Throws <see cref="InvalidOperationException"/> when <see cref="Monitors"/> lists no such
    /// monitor, and <see cref="PlatformNotSupportedException"/> for a window that is not fullscreen where the
    /// platform does not say where its monitors are, as on Wayland. Before the platform has reported its monitors,
    /// which on a player is while the startup world's scripts attach, there is no list to refuse by: the request is
    /// kept, and the window stays where the platform put it when the monitor is gone or the platform places the
    /// window itself. <see cref="Monitor"/> then reads where the window is.
    /// </summary>
    public unsafe void SetMonitor(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* ptr = bytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_window_set_monitor_by_id(Id.Value, (IntPtr)ptr, bytes.Length),
                "failed to move window to monitor"
            );
        }
    }

    /// <summary>
    /// The video mode the window holds its monitor in, or null when it is not in exclusive fullscreen.
    /// </summary>
    public unsafe VideoMode? VideoMode
    {
        get
        {
            int width = 0;
            int height = 0;
            int refreshRate = 0;
            byte found = NativeMethods.acacia_window_get_video_mode_by_id(
                Id.Value,
                (IntPtr)(&width),
                (IntPtr)(&height),
                (IntPtr)(&refreshRate)
            );
            return ReadFound(found, nameof(VideoMode)) ? new VideoMode(width, height, refreshRate) : null;
        }
    }

    /// <summary>
    /// Puts the window in exclusive fullscreen, holding its monitor in <paramref name="mode"/>; setting
    /// <see cref="Mode"/> to another mode gives the monitor back. Throws <see cref="InvalidOperationException"/>
    /// when the window's monitor does not list the mode, and <see cref="PlatformNotSupportedException"/> where it
    /// lists none: Wayland, the web and the mobile platforms. Before the platform has reported its monitors the
    /// request is kept: a mode that is gone leaves the monitor in its own, and a platform with no exclusive
    /// fullscreen makes the window borderless. <see cref="Mode"/> and <see cref="VideoMode"/> then read what the
    /// window got.
    /// </summary>
    public void SetVideoMode(VideoMode mode)
    {
        ThrowIfFailed(
            NativeMethods.acacia_window_set_video_mode_by_id(
                Id.Value,
                mode.Width,
                mode.Height,
                mode.RefreshRateMillihertz
            ),
            "failed to set window video mode"
        );
    }
}
