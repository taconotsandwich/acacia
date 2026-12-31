namespace Acacia.Engine.Audio;

/// <summary>A live mono generator with nominal peak amplitude 0.5. Square and saw waves use edge correction.</summary>
public readonly record struct AudioOscillatorOptions
{
    public AudioOscillatorOptions() { }

    public AudioWaveform Waveform { get; init; } = AudioWaveform.Sine;

    /// <summary>Base frequency in Hz, below half the mixer sample rate. Voice playback rate multiplies it.</summary>
    public double Frequency { get; init; } = 440;
    public uint NoiseSeed { get; init; } = 0x9E3779B9;

    internal FfiAudioOscillatorOptions ToNative()
    {
        if (!EnumGuards.IsDefined(Waveform))
            throw new ArgumentOutOfRangeException(nameof(Waveform));
        AudioGuards.RequireParameter(
            double.IsFinite(Frequency) && Frequency > 0,
            "frequency",
            "must be finite, positive, and below the mixer Nyquist frequency"
        );
        return new FfiAudioOscillatorOptions
        {
            Waveform = (byte)Waveform,
            Frequency = Frequency,
            NoiseSeed = NoiseSeed,
        };
    }

    internal static AudioOscillatorOptions From(FfiAudioOscillatorOptions value) =>
        new()
        {
            Waveform = (AudioWaveform)value.Waveform,
            Frequency = value.Frequency,
            NoiseSeed = value.NoiseSeed,
        };
}
