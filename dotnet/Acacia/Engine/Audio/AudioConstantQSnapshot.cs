using Acacia.Engine.Window;

namespace Acacia.Engine.Audio;

public sealed class AudioConstantQSnapshot
{
    public float[] Magnitudes { get; internal set; } = [];

    /// <summary>Radians relative to the last sample analyzed (DspSample - 1).</summary>
    public float[] Phases { get; internal set; } = [];
    public float MinHz { get; internal set; }
    public int BandsPerOctave { get; internal set; }
    public uint SampleRate { get; internal set; }

    /// <summary>Longest window; lower bands respond more slowly.</summary>
    public int WindowSize { get; internal set; }
    public ulong DspSample { get; internal set; }
    public ulong Sequence { get; internal set; }

    public float BandHz(int band) => BandsPerOctave == 0 ? 0f : MinHz * MathF.Pow(2f, (float)band / BandsPerOctave);

    public (float Hz, float Magnitude)? Peak()
    {
        if (Magnitudes.Length == 0)
            return null;
        int best = 0;
        for (int band = 1; band < Magnitudes.Length; band++)
            if (Magnitudes[band] > Magnitudes[best])
                best = band;
        return (BandHz(best), Magnitudes[best]);
    }
}
