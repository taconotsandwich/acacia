namespace Acacia.Engine.Audio;

public readonly record struct AudioEnvelopeOptions
{
    public AudioEnvelopeOptions() { }

    /// <summary>One-pole time constant in milliseconds; zero follows rising levels immediately.</summary>
    public float AttackMs { get; init; } = 10f;

    /// <summary>One-pole time constant in milliseconds; zero follows falling levels immediately.</summary>
    public float ReleaseMs { get; init; } = 100f;
    public int HopSize { get; init; } = 256;
    public AudioEnvelopeMode Mode { get; init; } = AudioEnvelopeMode.Peak;
}
