namespace Acacia.Engine;

/// <summary>Snapshot of a single clock's state in the engine clock table.</summary>
public readonly record struct ClockState(float Scale, bool Paused, float DeltaSeconds, double ElapsedSeconds);

/// <summary>
/// Provides frame timing information and clock-table controls. Values are
/// written by the engine before each dispatch cycle.
/// </summary>
public static class Time
{
    /// <summary>Name of the built-in scaled gameplay clock.</summary>
    public const string GameClock = "game";

    /// <summary>Name of the built-in unscaled real-time clock.</summary>
    public const string RealClock = "real";

    [ThreadStatic]
    private static float _deltaTime;
    [ThreadStatic]
    private static float _fixedDeltaTime;

    /// <summary>Time in seconds since the last frame (<see cref="GameClock"/>).</summary>
    public static float DeltaTime
    {
        get => _deltaTime;
        internal set => _deltaTime = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
    }

    /// <summary>Unscaled time in seconds since the last frame (<see cref="RealClock"/>).</summary>
    public static float UnscaledDeltaTime =>
        RequireNonNegativeNative(NativeMethods.acacia_time_get_unscaled_delta_time(), "unscaled delta time");

    /// <summary>Fixed timestep for physics updates.</summary>
    public static float FixedDeltaTime
    {
        get => _fixedDeltaTime > 0f ? _fixedDeltaTime : 1f / 60f;
        internal set => _fixedDeltaTime = RuntimeReferenceGuards.RequirePositive(value, nameof(value));
    }

    /// <summary>Total number of frames elapsed.</summary>
    public static ulong FrameCount => NativeMethods.acacia_time_get_frame_count();

    /// <summary>Total fixed iterations entered, including the current iteration.</summary>
    public static ulong FixedTickCount => NativeMethods.acacia_time_get_fixed_tick_count();

    public static double FixedElapsedTime => NativeMethods.acacia_time_get_fixed_elapsed();

    /// <summary>Total elapsed time in seconds since engine start (<see cref="GameClock"/>).</summary>
    public static double ElapsedTime =>
        RequireNonNegativeNativeDouble(NativeMethods.acacia_time_get_elapsed(), "elapsed time");

    /// <summary>Total unscaled elapsed time in seconds since engine start (<see cref="RealClock"/>).</summary>
    public static double UnscaledElapsedTime =>
        RequireNonNegativeNativeDouble(NativeMethods.acacia_time_get_unscaled_elapsed(), "unscaled elapsed time");

    /// <summary>Scale factor for the default <see cref="GameClock"/>. 1.0 = normal speed.</summary>
    public static float TimeScale
    {
        get => RequireNonNegativeNative(NativeMethods.acacia_time_get_scale(), "time scale");
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_time_set_scale(value), "failed to set time scale");
        }
    }

    /// <summary>Whether the default <see cref="GameClock"/> is paused.</summary>
    public static bool Paused
    {
        get => NativeMethods.acacia_time_get_paused() != 0;
        set => ThrowIfFailed(
            NativeMethods.acacia_time_set_paused(value ? (byte)1 : (byte)0),
            "failed to set time pause state");
    }

    /// <summary>Add a custom named clock initialized to 1.0x unpaused.</summary>
    public static unsafe void AddClock(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* ptr = bytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_time_add_clock((IntPtr)ptr, bytes.Length),
                $"failed to add clock '{name}'");
        }
    }

    /// <summary>Remove a custom named clock from the clock table.</summary>
    public static unsafe void RemoveClock(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* ptr = bytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_time_remove_clock((IntPtr)ptr, bytes.Length),
                $"failed to remove clock '{name}'");
        }
    }

    /// <summary>Check whether a named clock exists in the clock table.</summary>
    public static unsafe bool HasClock(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        byte exists = 0;
        fixed (byte* ptr = bytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_time_has_clock((IntPtr)ptr, bytes.Length, (IntPtr)(&exists)),
                $"failed to query clock '{name}'");
        }
        return exists != 0;
    }

    /// <summary>Read the state of a named clock in the clock table.</summary>
    public static unsafe ClockState GetClock(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        FfiClockState state = default;
        fixed (byte* ptr = bytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_time_get_clock((IntPtr)ptr, bytes.Length, (IntPtr)(&state)),
                $"failed to read clock '{name}'");
        }
        return new ClockState(
            RequireNonNegativeNative(state.Scale, "clock scale"),
            state.Paused != 0,
            RequireNonNegativeNative(state.DeltaSecs, "clock delta"),
            RequireNonNegativeNativeDouble(state.ElapsedSecs, "clock elapsed"));
    }

    /// <summary>Set the scale multiplier of a named clock.</summary>
    public static unsafe void SetClockScale(string name, float scale)
    {
        scale = RuntimeReferenceGuards.RequireNonNegative(scale, nameof(scale));
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* ptr = bytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_time_set_clock_scale((IntPtr)ptr, bytes.Length, scale),
                $"failed to set clock '{name}' scale");
        }
    }

    /// <summary>Pause or unpause a named clock.</summary>
    public static unsafe void SetClockPaused(string name, bool paused)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        fixed (byte* ptr = bytes)
        {
            ThrowIfFailed(
                NativeMethods.acacia_time_set_clock_paused((IntPtr)ptr, bytes.Length, paused ? (byte)1 : (byte)0),
                $"failed to set clock '{name}' pause state");
        }
    }

    private static float RequireNonNegativeNative(float value, string name)
    {
        if (!float.IsFinite(value) || value < 0f)
            throw new InvalidOperationException($"Native {name} must be finite and non-negative.");
        return value;
    }

    private static double RequireNonNegativeNativeDouble(double value, string name)
    {
        if (!double.IsFinite(value) || value < 0d)
            throw new InvalidOperationException($"Native {name} must be finite and non-negative.");
        return value;
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}

internal static unsafe class ClockNameCodec
{
    internal const int MaxUtf8Bytes = 64;

    internal static string ReadClockName(Func<IntPtr, int, IntPtr, StatusCode> reader, Action<StatusCode> check)
    {
        byte* buffer = stackalloc byte[MaxUtf8Bytes];
        uint written = 0;
        check(reader((IntPtr)buffer, MaxUtf8Bytes, (IntPtr)(&written)));
        if (written > MaxUtf8Bytes)
            throw new InvalidOperationException($"Native clock name length {written} exceeds {MaxUtf8Bytes} bytes.");
        return written == 0 ? string.Empty : System.Text.Encoding.UTF8.GetString(buffer, (int)written);
    }

    internal static void WriteClockName(
        string name,
        bool allowEmpty,
        Func<IntPtr, int, StatusCode> writer,
        Action<StatusCode> check)
    {
        ArgumentNullException.ThrowIfNull(name);
        if (allowEmpty && name.Length == 0)
        {
            check(writer(IntPtr.Zero, 0));
            return;
        }
        if (string.IsNullOrWhiteSpace(name) || name.Trim() != name)
            throw new ArgumentException("Clock name must not be empty or have surrounding whitespace.", nameof(name));
        int byteCount = System.Text.Encoding.UTF8.GetByteCount(name);
        if (byteCount > MaxUtf8Bytes)
            throw new ArgumentException($"Clock name exceeds {MaxUtf8Bytes} UTF-8 bytes.", nameof(name));
        byte* buffer = stackalloc byte[MaxUtf8Bytes];
        int encoded = System.Text.Encoding.UTF8.GetBytes(name.AsSpan(), new Span<byte>(buffer, MaxUtf8Bytes));
        check(writer((IntPtr)buffer, encoded));
    }
}
