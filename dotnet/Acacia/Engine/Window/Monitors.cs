using Acacia.Engine.Mathematics;
using static Acacia.Engine.NativeErrors;

namespace Acacia.Engine.Window;

/// <summary>
/// The monitors the platform reports. The list is empty until the window backend first reports it, which on a player
/// is after the startup world's scripts attach and before the first frame; <see cref="MonitorsChangedEvent"/> is
/// raised then and at every later change. The web lists no monitors and the mobile platforms one. A monitor is known
/// by its <see cref="MonitorInfo.Name"/>, which stays the same from one run to the next while the monitor stays on
/// the same connector.
/// </summary>
public static unsafe class Monitors
{
    /// <summary>Every monitor the platform reports, in its order.</summary>
    public static IReadOnlyList<MonitorInfo> List()
    {
        int count = NativeMethods.acacia_window_monitors_count();
        if (count < 0)
            throw new InvalidOperationException(Describe("Failed to read monitors"));
        var monitors = new MonitorInfo[count];
        for (int index = 0; index < count; index++)
            monitors[index] = Read(index);
        return monitors;
    }

    /// <summary>The monitor listed as <paramref name="name"/>, or null when the list has none of that name.</summary>
    public static MonitorInfo? Find(string name)
    {
        RuntimeReferenceGuards.RequireName(name, nameof(name));
        foreach (MonitorInfo monitor in List())
        {
            if (monitor.Name == name)
                return monitor;
        }
        return null;
    }

    /// <summary>
    /// The monitor the platform calls primary, or null where it names none, as on Wayland, or lists no monitors.
    /// </summary>
    public static MonitorInfo? Primary
    {
        get
        {
            foreach (MonitorInfo monitor in List())
            {
                if (monitor.IsPrimary)
                    return monitor;
            }
            return null;
        }
    }

    /// <summary>Zero until the platform first reports the list, then one more with every change of it.</summary>
    public static ulong Generation
    {
        get
        {
            ulong value = 0;
            ThrowIfFailed(
                NativeMethods.acacia_window_monitors_get_generation((IntPtr)(&value)),
                "failed to read monitor generation"
            );
            return value;
        }
    }

    private static MonitorInfo Read(int index)
    {
        FfiMonitorInfo value = default;
        ThrowIfFailed(NativeMethods.acacia_window_monitors_get(index, (IntPtr)(&value)), "failed to read monitor");
        string name = ReadText(
            (buffer, length) => NativeMethods.acacia_window_monitors_get_name(index, buffer, length),
            "monitor name"
        );
        var modes = new VideoMode[Math.Max(value.VideoModeCount, 0)];
        for (int modeIndex = 0; modeIndex < modes.Length; modeIndex++)
        {
            int width = 0;
            int height = 0;
            int refreshRate = 0;
            ThrowIfFailed(
                NativeMethods.acacia_window_monitors_get_video_mode(
                    index,
                    modeIndex,
                    (IntPtr)(&width),
                    (IntPtr)(&height),
                    (IntPtr)(&refreshRate)
                ),
                "failed to read monitor video mode"
            );
            modes[modeIndex] = new VideoMode(width, height, refreshRate);
        }
        return Decode(value, name, modes);
    }

    /// <summary>The list entry the native <paramref name="value"/> stands for.</summary>
    internal static MonitorInfo Decode(FfiMonitorInfo value, string name, IReadOnlyList<VideoMode> videoModes) =>
        new(
            name,
            ReadFlag(value.HasPosition, nameof(MonitorInfo.Position))
                ? new Vector2Int(value.PositionX, value.PositionY)
                : null,
            value.Width,
            value.Height,
            value.ScaleFactor,
            value.RefreshRateMillihertz == 0 ? null : value.RefreshRateMillihertz,
            ReadFlag(value.IsPrimary, nameof(MonitorInfo.IsPrimary)),
            videoModes
        );

    /// <summary>
    /// Read text a native call copies into a buffer: the call answers the byte length when the text fits, its negated
    /// length when the buffer is too small, and <see cref="int.MinValue"/> when it failed.
    /// </summary>
    internal static string ReadText(Func<IntPtr, int, int> read, string what)
    {
        int required = read(IntPtr.Zero, 0);
        if (required == int.MinValue)
            throw new InvalidOperationException(Describe($"Failed to read {what}"));
        if (required == 0)
            return string.Empty;

        byte[] bytes = new byte[Math.Abs(required)];
        fixed (byte* ptr = bytes)
        {
            int written = read((IntPtr)ptr, bytes.Length);
            if (written == int.MinValue)
                throw new InvalidOperationException(Describe($"Failed to read {what}"));
            if (written != bytes.Length)
                throw new InvalidOperationException($"Native {what} buffer contract was violated.");
            return RuntimeReferenceGuards.GetUtf8String(bytes);
        }
    }

    private static bool ReadFlag(byte value, string name)
    {
        if (value is 0)
            return false;
        if (value is 1)
            return true;
        throw new InvalidOperationException($"Monitor {name} returned invalid native boolean value {value}.");
    }
}
