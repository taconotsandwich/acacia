namespace Acacia.Engine.Audio;

internal readonly record struct AudioModalOptions
{
    private readonly float? _fundamentalHz;

    public AudioModalMaterial Material { get; init; }
    public float FundamentalHz
    {
        get => _fundamentalHz ?? 440f;
        init => _fundamentalHz = AudioUnset.Store(value, 440f);
    }

    /// <summary>Replaces the material's preset when not empty; frequencies are then in Hz.</summary>
    public IReadOnlyList<AudioModalMode>? Modes { get; init; }
}
