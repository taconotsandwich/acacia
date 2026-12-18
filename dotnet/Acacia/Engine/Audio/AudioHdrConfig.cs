namespace Acacia.Engine.Audio;

/// <summary>An HDR window: the loudest voice under a bus moves it and every voice under the bus follows.</summary>
public sealed record AudioHdrConfig
{
    /// <summary>Window top in decibels. Louder input moves the window up.</summary>
    public float ThresholdDb { get; init; } = -12f;

    /// <summary>Input decibels per output decibel above the threshold, at least one.</summary>
    public float Ratio { get; init; } = 4f;

    /// <summary>Time constant of the window moving up. Zero moves it within 32 frames.</summary>
    public float AttackSeconds { get; init; }

    /// <summary>How fast the window falls back, read by <see cref="ReleaseMode"/>.</summary>
    public float ReleaseSeconds { get; init; } = 1f;

    /// <summary>The shape of the fall back.</summary>
    public AudioHdrReleaseMode ReleaseMode { get; init; } = AudioHdrReleaseMode.Exponential;
}
