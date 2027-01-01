namespace Acacia.Engine.Audio;

public readonly record struct AudioEnvelopeOptions
{
    private readonly float? _attackMs;
    private readonly float? _releaseMs;
    private readonly int? _hopSize;

    /// <summary>One-pole time constant in milliseconds; zero follows rising levels immediately.</summary>
    public float AttackMs
    {
        get => _attackMs ?? 10f;
        init => _attackMs = AudioUnset.Store(value, 10f);
    }

    /// <summary>One-pole time constant in milliseconds; zero follows falling levels immediately.</summary>
    public float ReleaseMs
    {
        get => _releaseMs ?? 100f;
        init => _releaseMs = AudioUnset.Store(value, 100f);
    }
    public int HopSize
    {
        get => _hopSize ?? 256;
        init => _hopSize = AudioUnset.Store(value, 256);
    }
    public AudioEnvelopeMode Mode { get; init; }
}
