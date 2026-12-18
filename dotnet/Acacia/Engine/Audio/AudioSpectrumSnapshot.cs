using Acacia.Engine.Window;

namespace Acacia.Engine.Audio;

/// <summary>One analysis, as the game reads it.</summary>
public sealed class AudioSpectrumSnapshot
{
    /// <summary>
    /// Linear magnitudes for the selected bin range. A full-scale sine centered on a bin reads 1.0 there.
    /// </summary>
    public float[] Magnitudes { get; internal set; } = [];

    /// <summary>Phase in radians (-PI..PI), relative to the oldest window sample; zero for a zero-valued bin.</summary>
    public float[] Phases { get; internal set; } = [];

    /// <summary>Index of the first selected bin in the full DC-to-Nyquist transform.</summary>
    public int FirstBin { get; internal set; }

    /// <summary>The rate the analyzed audio ran at.</summary>
    public uint SampleRate { get; internal set; }
    public int WindowSize { get; internal set; }

    /// <summary>The output DSP clock just past the last sample analyzed.</summary>
    public ulong DspSample { get; internal set; }

    /// <summary>Analyses completed since the tap started; the same value as last time means nothing new.</summary>
    public ulong Sequence { get; internal set; }

    /// <summary>The RMS level of the analyzed window, before the taper.</summary>
    public float Rms { get; internal set; }

    /// <summary>Hz between neighboring bins.</summary>
    public float BinWidthHz() => WindowSize == 0 ? 0f : (float)SampleRate / WindowSize;

    /// <summary>The frequency at the center of <paramref name="bin"/>.</summary>
    public float BinHz(int bin) => ((float)FirstBin + bin) * BinWidthHz();

    /// <summary>The loudest bin; null for an empty snapshot.</summary>
    public (float Hz, float Magnitude)? Peak()
    {
        if (Magnitudes.Length == 0)
            return null;
        int best = 0;
        for (int bin = 1; bin < Magnitudes.Length; bin++)
        {
            if (Magnitudes[bin] > Magnitudes[best])
                best = bin;
        }
        return (BinHz(best), Magnitudes[best]);
    }

    /// <summary>The magnitude of the bin nearest <paramref name="hz"/>; zero outside the range.</summary>
    public float MagnitudeAt(float hz)
    {
        float width = BinWidthHz();
        if (width <= 0f || !float.IsFinite(hz) || hz < 0f)
            return 0f;
        float bin = MathF.Round(hz / width, MidpointRounding.AwayFromZero) - FirstBin;
        return bin >= 0f && bin < Magnitudes.Length ? Magnitudes[(int)bin] : 0f;
    }

    /// <summary>The magnitude-weighted mean frequency; zero for silence.</summary>
    public float CentroidHz()
    {
        float total = 0f;
        float weighted = 0f;
        for (int bin = 0; bin < Magnitudes.Length; bin++)
        {
            total += Magnitudes[bin];
            weighted += BinHz(bin) * Magnitudes[bin];
        }
        return total <= 0f ? 0f : weighted / total;
    }
}
