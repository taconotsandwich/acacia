namespace Acacia.Engine.Audio;

internal readonly record struct AudioModalOptions
{
    public AudioModalOptions() { }

    public AudioModalMaterial Material { get; init; } = AudioModalMaterial.Metal;
    public float FundamentalHz { get; init; } = 440f;

    /// <summary>Replaces the material's preset when not empty; frequencies are then in Hz.</summary>
    public IReadOnlyList<AudioModalMode>? Modes { get; init; }
}
