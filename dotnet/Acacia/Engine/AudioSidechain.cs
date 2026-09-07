namespace Acacia.Engine;

public readonly record struct AudioSidechain
{
    public float ThresholdDb { get; init; }
    public float Ratio { get; init; }
    public float AttackSeconds { get; init; }
    public float ReleaseSeconds { get; init; }

    public static AudioSidechain Default => new()
    {
        ThresholdDb = -24f, Ratio = 4f, AttackSeconds = 0.01f, ReleaseSeconds = 0.1f,
    };

    internal FfiAudioSidechain ToNative()
    {
        AudioGuards.RequireFinite(ThresholdDb, nameof(ThresholdDb));
        AudioGuards.RequireFinite(Ratio, nameof(Ratio));
        ArgumentOutOfRangeException.ThrowIfLessThan(Ratio, 1f);
        AudioGuards.RequireNonNegative(AttackSeconds, nameof(AttackSeconds));
        AudioGuards.RequireNonNegative(ReleaseSeconds, nameof(ReleaseSeconds));
        AudioGuards.RequireFinite(AttackSeconds * 1000f, nameof(AttackSeconds));
        AudioGuards.RequireFinite(ReleaseSeconds * 1000f, nameof(ReleaseSeconds));
        return new FfiAudioSidechain
        {
            ThresholdDb = ThresholdDb, Ratio = Ratio,
            AttackSeconds = AttackSeconds, ReleaseSeconds = ReleaseSeconds,
        };
    }
}
