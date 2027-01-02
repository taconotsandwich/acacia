namespace Acacia.Engine;

/// <summary>
/// Provides frame timing information and clock-table controls. Values are
/// written by the engine before each dispatch cycle.
/// </summary>
public static class Time
{
    /// <summary>Name of the built-in scaled gameplay clock.</summary>
    internal const string GameClock = "game";

    /// <summary>Name of the built-in unscaled real-time clock.</summary>
    internal const string RealClock = "real";

    [ThreadStatic]
    private static float _deltaTime;

    [ThreadStatic]
    private static float _fixedDeltaTime;

    /// <summary>Time in seconds since the last frame (<see cref="ClockId.Game"/>).</summary>
    public static float DeltaTime
    {
        get => _deltaTime;
        internal set => _deltaTime = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
    }

    /// <summary>Unscaled time in seconds since the last frame (<see cref="ClockId.Real"/>).</summary>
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

    /// <summary>Fixed time in seconds since engine start.</summary>
    public static double FixedElapsedTime => NativeMethods.acacia_time_get_fixed_elapsed();

    /// <summary>Total elapsed time in seconds since engine start (<see cref="ClockId.Game"/>).</summary>
    public static double ElapsedTime =>
        RequireNonNegativeNativeDouble(NativeMethods.acacia_time_get_elapsed(), "elapsed time");

    /// <summary>Total unscaled elapsed time in seconds since engine start (<see cref="ClockId.Real"/>).</summary>
    public static double UnscaledElapsedTime =>
        RequireNonNegativeNativeDouble(NativeMethods.acacia_time_get_unscaled_elapsed(), "unscaled elapsed time");

    /// <summary>Scale factor for the default <see cref="ClockId.Game"/>. 1.0 = normal speed.</summary>
    public static float TimeScale
    {
        get => RequireNonNegativeNative(NativeMethods.acacia_time_get_scale(), "time scale");
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_time_set_scale(value), "failed to set time scale");
        }
    }

    /// <summary>Whether the default <see cref="ClockId.Game"/> is paused.</summary>
    public static bool Paused
    {
        get => NativeMethods.acacia_time_get_paused() != 0;
        set =>
            ThrowIfFailed(
                NativeMethods.acacia_time_set_paused(value ? (byte)1 : (byte)0),
                "failed to set time pause state"
            );
    }

    /// <summary>The state of the built-in <see cref="ClockId.Game"/> clock.</summary>
    public static ClockState Game =>
        new(
            TimeScale,
            Paused,
            RequireNonNegativeNative(NativeMethods.acacia_time_get_delta_time(), "delta time"),
            ElapsedTime
        );

    /// <summary>The state of the built-in <see cref="ClockId.Real"/> clock.</summary>
    public static ClockState Real => new(1f, false, UnscaledDeltaTime, UnscaledElapsedTime);

    /// <summary>Add a custom clock, running at 1.0x and not paused.</summary>
    /// <exception cref="ClockException">The clock exists already.</exception>
    public static unsafe void AddClock(ClockId clock)
    {
        byte* name = stackalloc byte[ClockNameCodec.MaxUtf8Bytes];
        ThrowIfFailed(
            NativeMethods.acacia_time_add_clock((IntPtr)name, clock.EncodeUtf8(name)),
            ClockError.AlreadyExists,
            clock
        );
    }

    /// <summary>Remove a custom clock.</summary>
    /// <exception cref="ClockException">The clock is built in, or does not exist.</exception>
    public static unsafe void RemoveClock(ClockId clock)
    {
        if (clock.IsGame || clock.IsReal)
            throw new ClockException(ClockError.CannotRemoveBuiltin, clock);
        byte* name = stackalloc byte[ClockNameCodec.MaxUtf8Bytes];
        ThrowIfFailed(
            NativeMethods.acacia_time_remove_clock((IntPtr)name, clock.EncodeUtf8(name)),
            ClockError.NotFound,
            clock
        );
    }

    /// <summary>Whether <paramref name="clock"/> exists.</summary>
    public static unsafe bool HasClock(ClockId clock)
    {
        byte* name = stackalloc byte[ClockNameCodec.MaxUtf8Bytes];
        byte exists = 0;
        ThrowIfFailed(
            NativeMethods.acacia_time_has_clock((IntPtr)name, clock.EncodeUtf8(name), (IntPtr)(&exists)),
            "failed to query a clock"
        );
        return exists != 0;
    }

    /// <summary>Read the state of <paramref name="clock"/>.</summary>
    /// <returns>Whether the clock exists.</returns>
    public static unsafe bool TryGetClock(ClockId clock, out ClockState state)
    {
        if (clock.IsGame || clock.IsReal)
        {
            state = clock.IsGame ? Game : Real;
            return true;
        }
        state = default;
        byte* name = stackalloc byte[ClockNameCodec.MaxUtf8Bytes];
        FfiClockState native = default;
        StatusCode status = NativeMethods.acacia_time_get_clock(
            (IntPtr)name,
            clock.EncodeUtf8(name),
            (IntPtr)(&native)
        );
        if (status == StatusCode.InvalidArgument)
            return false;
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe($"failed to read clock '{clock}'", status));
        state = new ClockState(
            RequireNonNegativeNative(native.Scale, "clock scale"),
            native.Paused != 0,
            RequireNonNegativeNative(native.DeltaSecs, "clock delta"),
            RequireNonNegativeNativeDouble(native.ElapsedSecs, "clock elapsed")
        );
        return true;
    }

    /// <summary>Set the scale multiplier of <paramref name="clock"/>.</summary>
    /// <exception cref="ClockException">
    /// The clock is <see cref="ClockId.Real"/>, or does not exist.
    /// </exception>
    public static unsafe void SetClockScale(ClockId clock, float scale)
    {
        scale = RuntimeReferenceGuards.RequireNonNegative(scale, nameof(scale));
        if (clock.IsReal)
            throw new ClockException(ClockError.ImmutableClock, clock);
        byte* name = stackalloc byte[ClockNameCodec.MaxUtf8Bytes];
        ThrowIfFailed(
            NativeMethods.acacia_time_set_clock_scale((IntPtr)name, clock.EncodeUtf8(name), scale),
            ClockError.NotFound,
            clock
        );
    }

    /// <summary>Pause or unpause <paramref name="clock"/>.</summary>
    /// <exception cref="ClockException">
    /// The clock is <see cref="ClockId.Real"/>, or does not exist.
    /// </exception>
    public static unsafe void SetClockPaused(ClockId clock, bool paused)
    {
        if (clock.IsReal)
            throw new ClockException(ClockError.ImmutableClock, clock);
        byte* name = stackalloc byte[ClockNameCodec.MaxUtf8Bytes];
        ThrowIfFailed(
            NativeMethods.acacia_time_set_clock_paused(
                (IntPtr)name,
                clock.EncodeUtf8(name),
                paused ? (byte)1 : (byte)0
            ),
            ClockError.NotFound,
            clock
        );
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

    private static void ThrowIfFailed(StatusCode status, ClockError refusal, ClockId clock)
    {
        if (status == StatusCode.InvalidArgument)
            throw new ClockException(refusal, clock);
        ThrowIfFailed(status, "failed to change a clock");
    }
}
