namespace Acacia.Engine;

public readonly record struct AudioOnsetOptions
{
    public AudioOnsetOptions() { }
    public int WindowSize { get; init; } = 1024;
    public int HopSize { get; init; } = 256;
    /// <summary>Threshold is preceding flux mean plus this many standard deviations.</summary>
    public float Sensitivity { get; init; } = 1.5f;
    public float HistoryMs { get; init; } = 200f;
    public float MinIntervalMs { get; init; } = 50f;
    public float SilenceDb { get; init; } = -60f;
    public int EventCapacity { get; init; } = 64;
}

/// <summary>Detected window center on the DSP clock and its positive spectral flux.</summary>
public readonly record struct AudioOnsetEvent(ulong DspSample, float Strength, uint SampleRate);

/// <summary>Newest hop and cumulative event counts since start/reset. Overflow drops new events.</summary>
public readonly record struct AudioOnsetSnapshot(float Flux, float Threshold, float Rms, uint SampleRate,
    ulong DspSample, ulong Sequence, ulong OnsetCount, ulong LastOnsetSample, ulong DroppedEvents);

public enum AudioEnvelopeMode : byte
{
    Peak = 0,
    Rms = 1,
}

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

/// <summary>Linear amplitude after sample-rate smoothing; RMS mode smooths channel-averaged power.</summary>
public readonly record struct AudioEnvelopeSnapshot(float Level, uint SampleRate, ulong DspSample, ulong Sequence);

public readonly record struct AudioConstantQOptions
{
    public AudioConstantQOptions() { }
    public float MinHz { get; init; } = 55f;
    public int Bands { get; init; } = 84;
    public int BandsPerOctave { get; init; } = 12;
    public int HopSize { get; init; } = 1024;
    public AudioSpectrumWindow Window { get; init; } = AudioSpectrumWindow.Hann;
}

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
        if (Magnitudes.Length == 0) return null;
        int best = 0;
        for (int band = 1; band < Magnitudes.Length; band++)
            if (Magnitudes[band] > Magnitudes[best]) best = band;
        return (BandHz(best), Magnitudes[best]);
    }
}

/// <summary>
/// The taper applied to a window before its transform. A taper trades the exact reading of a tone centered on a bin for
/// less leakage from tones between bins.
/// </summary>
public enum AudioSpectrumWindow : byte
{
    /// <summary>No taper: exact for tones centered on a bin, leaky otherwise.</summary>
    Rectangular = 0,
    /// <summary>The usual choice for a live display.</summary>
    Hann = 1,
    Hamming = 2,
    /// <summary>Three-term Blackman window.</summary>
    Blackman = 3,
    Triangle = 4,
    BlackmanHarris = 5,
}

/// <summary>How a spectrum tap analyzes.</summary>
public readonly record struct AudioSpectrumOptions
{
    public AudioSpectrumOptions() { }

    /// <summary>
    /// Samples per analysis, a power of two in 128..16384. A longer window tells nearby frequencies apart; a shorter one
    /// follows changes sooner.
    /// </summary>
    public int WindowSize { get; init; } = 2048;
    public AudioSpectrumWindow Window { get; init; } = AudioSpectrumWindow.Hann;
    /// <summary>Samples between analyses, at most the window; 0 takes half the window.</summary>
    public int HopSize { get; init; } = 0;
    /// <summary>Include bins centered at or above this frequency.</summary>
    public float MinHz { get; init; } = 0f;
    /// <summary>Include bins centered at or below this frequency; null uses Nyquist.</summary>
    public float? MaxHz { get; init; }
}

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

/// <summary>
/// The loudness of a bus, as the game reads it. Levels are in LUFS, dB relative to full scale after K-weighting; minus
/// infinity means nothing loud enough to measure has been heard.
/// </summary>
/// <param name="MomentaryLufs">The last 400 ms.</param>
/// <param name="ShortTermLufs">The last 3 s.</param>
/// <param name="IntegratedLufs">
/// Everything since the tap started or was reset, gated as BS.1770 gates: silence and passages 10 LU under the rest do not
/// count.
/// </param>
/// <param name="MaxMomentaryLufs">The loudest 400 ms since the start.</param>
/// <param name="MaxShortTermLufs">The loudest 3 s since the start.</param>
/// <param name="TruePeakDbtp">The highest peak since the start, between samples too, in dB relative to full scale.</param>
/// <param name="LoudnessRangeLu">Gated short-term 95th minus 10th percentile; zero before a measurement.</param>
/// <param name="Percentile10Lufs">Gated short-term 10th percentile, quantized to 0.1 LU.</param>
/// <param name="Percentile95Lufs">Gated short-term 95th percentile, quantized to 0.1 LU.</param>
/// <param name="SampleRate">The rate the measured audio ran at.</param>
/// <param name="DspSample">The output DSP clock just past the last sample measured.</param>
/// <param name="Sequence">
/// Publications since the tap started, one per 100 ms block and one per reset; the same value as last time means nothing new.
/// </param>
public readonly record struct AudioLoudnessSnapshot(
    float MomentaryLufs,
    float ShortTermLufs,
    float IntegratedLufs,
    float MaxMomentaryLufs,
    float MaxShortTermLufs,
    float TruePeakDbtp,
    float LoudnessRangeLu,
    float Percentile10Lufs,
    float Percentile95Lufs,
    uint SampleRate,
    ulong DspSample,
    ulong Sequence);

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
