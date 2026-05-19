namespace Acacia.Engine;

/// <summary>
/// Provides frame timing information. Values are written by the engine
/// before each dispatch cycle.
/// </summary>
public static class Time
{
    /// <summary>Time in seconds since the last frame.</summary>
    public static float DeltaTime { get; internal set; }

    /// <summary>Fixed timestep for physics updates.</summary>
    public static float FixedDeltaTime { get; internal set; }

    /// <summary>Total number of frames elapsed.</summary>
    public static ulong FrameCount { get; internal set; }

    /// <summary>Total elapsed time in seconds since engine start.</summary>
    public static double ElapsedTime => NativeMethods.acacia_time_get_elapsed();

    /// <summary>Scale factor for time progression. 1.0 = normal speed.</summary>
    public static float TimeScale
    {
        get => NativeMethods.acacia_time_get_scale();
        set => NativeMethods.acacia_time_set_scale(value);
    }
}
