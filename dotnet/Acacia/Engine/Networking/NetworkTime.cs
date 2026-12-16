namespace Acacia.Engine.Networking;

/// <summary>A confirmed authority sample. Durations are seconds; ServerTick is never extrapolated.</summary>
public readonly record struct NetworkTime(
    ulong ServerTick,
    double ServerElapsed,
    double FixedDeltaTime,
    double RoundTripTime,
    double SampleAge
)
{
    /// <summary>Assumes symmetric transit time. Use ServerTick for authoritative ordering.</summary>
    public double EstimatedServerElapsed => ServerElapsed + RoundTripTime * 0.5 + SampleAge;
}
