namespace Acacia.Engine.Audio;

/// <summary>
/// The loudness of a bus, as the game reads it. Levels are in LUFS, dB relative to full scale after K-weighting; minus
/// infinity means nothing loud enough to measure has been heard.
/// </summary>
/// <param name="MomentaryLufs">The last 400 ms.</param>
/// <param name="ShortTermLufs">The last 3 s.</param>
/// <param name="IntegratedLufs">
/// Everything since the tap started or was reset, gated as BS.1770 gates: silence and passages 10 LU under the rest do
/// not
/// count.
/// </param>
/// <param name="MaxMomentaryLufs">The loudest 400 ms since the start.</param>
/// <param name="MaxShortTermLufs">The loudest 3 s since the start.</param>
/// <param name="TruePeakDbtp">
/// The highest peak since the start, between samples too, in dB relative to full scale.
/// </param>
/// <param name="LoudnessRangeLu">Gated short-term 95th minus 10th percentile; zero before a measurement.</param>
/// <param name="Percentile10Lufs">Gated short-term 10th percentile, quantized to 0.1 LU.</param>
/// <param name="Percentile95Lufs">Gated short-term 95th percentile, quantized to 0.1 LU.</param>
/// <param name="SampleRate">The rate the measured audio ran at.</param>
/// <param name="DspSample">The output DSP clock just past the last sample measured.</param>
/// <param name="Sequence">
/// Publications since the tap started, one per 100 ms block and one per reset; the same value as last time means
/// nothing new.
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
    ulong Sequence
);
