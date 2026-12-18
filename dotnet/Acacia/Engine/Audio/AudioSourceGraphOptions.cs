namespace Acacia.Engine.Audio;

public readonly record struct AudioSourceGraphOptions
{
    public AudioSourceGraphOptions() { }

    /// <summary>Seconds rendered after completion or key-off, including feedback and effect tails; 0..600.</summary>
    public float TailSeconds { get; init; } = 2;

    /// <summary>Bound on queued and future controls per voice; 1..4096. Full queues reject writes.</summary>
    public uint ControlCapacity { get; init; } = 256;

    internal void Validate()
    {
        if (!float.IsFinite(TailSeconds) || TailSeconds is < 0 or > 600)
            throw new ArgumentOutOfRangeException(nameof(TailSeconds));
        if (ControlCapacity is < 1 or > 4096)
            throw new ArgumentOutOfRangeException(nameof(ControlCapacity));
    }
}
