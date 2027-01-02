namespace Acacia.Engine;

/// <summary>The state of one clock of <see cref="Time"/> when it was read.</summary>
public readonly record struct ClockState
{
    internal ClockState(float scale, bool paused, float deltaTime, double elapsedTime)
    {
        Scale = scale;
        Paused = paused;
        DeltaTime = deltaTime;
        ElapsedTime = elapsedTime;
    }

    /// <summary>Scale multiplier, 1.0 for normal speed.</summary>
    public float Scale { get; }

    /// <summary>Whether the clock stands still.</summary>
    public bool Paused { get; }

    /// <summary>Seconds the clock advanced in the current frame.</summary>
    public float DeltaTime { get; }

    /// <summary>Seconds the clock has run.</summary>
    public double ElapsedTime { get; }
}
