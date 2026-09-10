namespace Acacia.Engine;

/// <summary>
/// Provides frame timing information. Values are written by the engine
/// before each dispatch cycle.
/// </summary>
public static class Time
{
    [ThreadStatic]
    private static float _deltaTime;
    [ThreadStatic]
    private static float _fixedDeltaTime;

    /// <summary>Time in seconds since the last frame.</summary>
    public static float DeltaTime
    {
        get => _deltaTime;
        internal set => _deltaTime = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
    }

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
    public static ulong FixedFrameCount => NativeMethods.acacia_time_get_fixed_frame_count();

    public static double FixedElapsedTime => NativeMethods.acacia_time_get_fixed_elapsed();

    /// <summary>Total elapsed time in seconds since engine start.</summary>
    public static double ElapsedTime
    {
        get
        {
            double value = NativeMethods.acacia_time_get_elapsed();
            if (!double.IsFinite(value) || value < 0d)
                throw new InvalidOperationException("Native elapsed time must be finite and non-negative.");
            return value;
        }
    }

    /// <summary>Scale factor for time progression. 1.0 = normal speed.</summary>
    public static float TimeScale
    {
        get => RequireNonNegativeNative(NativeMethods.acacia_time_get_scale(), "time scale");
        set
        {
            value = RuntimeReferenceGuards.RequireNonNegative(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_time_set_scale(value), "failed to set time scale");
        }
    }

    private static float RequireNonNegativeNative(float value, string name)
    {
        if (!float.IsFinite(value) || value < 0f)
            throw new InvalidOperationException($"Native {name} must be finite and non-negative.");
        return value;
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
