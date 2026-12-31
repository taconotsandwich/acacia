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
        AudioGuards.RequireGraph(
            TailSeconds is >= 0f and <= 600f,
            "source graph definition: tail duration must be finite and in 0..=600 seconds"
        );
        AudioGuards.RequireGraph(
            ControlCapacity is >= 1 and <= 4096,
            "source graph definition: control capacity must be in 1..=4096"
        );
    }
}
