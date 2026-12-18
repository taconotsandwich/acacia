namespace Acacia.Engine.Audio;

/// <summary>
/// Three-second windows measured every 100 ms, above -70 LUFS before relative gating.
/// The final bin also includes all levels above the finite histogram range.
/// </summary>
public sealed class AudioLoudnessHistogram
{
    public const float MinLufs = -70f;
    public const float BinWidthLu = 0.1f;
    public const int BinCount = 1000;
    public AudioLoudnessSnapshot Snapshot { get; internal set; }
    public ulong[] Counts { get; internal set; } = [];

    public float BinLufs(int bin) => MinLufs + (bin + 0.5f) * BinWidthLu;
}
