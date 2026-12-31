namespace Acacia.Engine.Audio;

public sealed record AudioClipAnalysisOptions
{
    public ulong StartFrame { get; init; }
    public ulong? EndFrame { get; init; }
    public bool Loudness { get; init; } = true;
    public AudioEnvelopeOptions? Envelope { get; init; }
    public AudioSpectrumOptions? Spectrum { get; init; }
    public AudioConstantQOptions? ConstantQ { get; init; }
    public AudioOnsetOptions? Onset { get; init; }

    private static uint Unsigned(int value, string name)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(value, name);
        return (uint)value;
    }

    internal FfiAudioClipAnalysisOptions ToNative()
    {
        AudioGuards.RequireParameter(
            EndFrame is not ulong end || end >= StartFrame,
            "offline analysis range",
            "must be ordered source frames within the clip"
        );
        FfiAudioClipAnalysisOptions value = new()
        {
            Flags = (Loudness ? 1u : 0u) | (EndFrame.HasValue ? 32u : 0u),
            StartFrame = StartFrame,
            EndFrame = EndFrame ?? 0,
        };
        if (Envelope is { } envelope)
        {
            value.Flags |= 2;
            value.EnvelopeAttackMs = envelope.AttackMs;
            value.EnvelopeReleaseMs = envelope.ReleaseMs;
            value.EnvelopeHopSize = Unsigned(envelope.HopSize, nameof(envelope.HopSize));
            value.EnvelopeMode = (uint)envelope.Mode;
        }
        if (Spectrum is { } spectrum)
        {
            AudioGuards.RequireParameter(
                spectrum.MaxHz is not float maximum || (float.IsFinite(maximum) && maximum >= spectrum.MinHz),
                "frequency_range",
                "must be finite and within 0..=Nyquist, with min <= max"
            );
            value.Flags |= 4;
            value.SpectrumWindowSize = Unsigned(spectrum.WindowSize, nameof(spectrum.WindowSize));
            value.SpectrumHopSize = Unsigned(spectrum.HopSize, nameof(spectrum.HopSize));
            value.SpectrumWindow = (uint)spectrum.Window;
            value.SpectrumMinHz = spectrum.MinHz;
            value.SpectrumMaxHz = spectrum.MaxHz ?? -1f;
        }
        if (ConstantQ is { } constantQ)
        {
            value.Flags |= 8;
            value.ConstantQMinHz = constantQ.MinHz;
            value.ConstantQBands = Unsigned(constantQ.Bands, nameof(constantQ.Bands));
            value.ConstantQBandsPerOctave = Unsigned(constantQ.BandsPerOctave, nameof(constantQ.BandsPerOctave));
            value.ConstantQHopSize = Unsigned(constantQ.HopSize, nameof(constantQ.HopSize));
            value.ConstantQWindow = (uint)constantQ.Window;
        }
        if (Onset is { } onset)
        {
            value.Flags |= 16;
            value.OnsetWindowSize = Unsigned(onset.WindowSize, nameof(onset.WindowSize));
            value.OnsetHopSize = Unsigned(onset.HopSize, nameof(onset.HopSize));
            value.OnsetSensitivity = onset.Sensitivity;
            value.OnsetHistoryMs = onset.HistoryMs;
            value.OnsetMinIntervalMs = onset.MinIntervalMs;
            value.OnsetSilenceDb = onset.SilenceDb;
            value.OnsetEventCapacity = Unsigned(onset.EventCapacity, nameof(onset.EventCapacity));
        }
        return value;
    }
}
