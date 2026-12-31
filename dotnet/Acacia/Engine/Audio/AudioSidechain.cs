namespace Acacia.Engine.Audio;

internal readonly record struct AudioSidechain
{
    public float ThresholdDb { get; init; }
    public float Ratio { get; init; }
    public float AttackSeconds { get; init; }
    public float ReleaseSeconds { get; init; }

    public static AudioSidechain Default =>
        new()
        {
            ThresholdDb = -24f,
            Ratio = 4f,
            AttackSeconds = 0.01f,
            ReleaseSeconds = 0.1f,
        };

    internal FfiAudioSidechain ToNative()
    {
        AudioGuards.RequireParameter(
            float.IsFinite(ThresholdDb)
                && float.IsFinite(Ratio)
                && Ratio >= 1f
                && float.IsFinite(AttackSeconds * 1000f)
                && AttackSeconds >= 0f
                && float.IsFinite(ReleaseSeconds * 1000f)
                && ReleaseSeconds >= 0f,
            "sidechain",
            "invalid key, parameters, or routing cycle"
        );
        return new FfiAudioSidechain
        {
            ThresholdDb = ThresholdDb,
            Ratio = Ratio,
            AttackSeconds = AttackSeconds,
            ReleaseSeconds = ReleaseSeconds,
        };
    }
}
