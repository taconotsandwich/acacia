namespace Acacia.Engine.Audio;

/// <summary>
/// Which parameter of an effect a call means. The parameter enum of each built-in effect, such as <see
/// cref="AudioGainParam"/>, converts to it. The parameters of a custom effect are found by name on the effect itself.
/// The default value names no parameter.
/// </summary>
public readonly record struct AudioEffectParameterId
{
    private AudioEffectParameterId(uint code) => Code = code;

    internal static AudioEffectParameterId At(AudioEffectKind kind, int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        ArgumentOutOfRangeException.ThrowIfGreaterThan(index, ushort.MaxValue);
        return new(((uint)kind + 1) << 16 | (uint)index);
    }

    internal static AudioEffectParameterId FromCode(uint code)
    {
        uint kind = (code >> 16) - 1;
        if (kind > byte.MaxValue || !EnumGuards.IsDefined((AudioEffectKind)kind))
            throw new InvalidOperationException("Invalid native audio effect parameter.");
        return new(code);
    }

    internal static AudioEffectParameterId[] All(AudioEffectKind kind, int count)
    {
        var parameters = new AudioEffectParameterId[count];
        for (int index = 0; index < count; index++)
            parameters[index] = At(kind, index);
        return parameters;
    }

    internal uint Code { get; }

    internal uint RequireCode()
    {
        if (Code == 0)
            throw new InvalidOperationException("Audio effect parameter is empty.");
        return Code;
    }

    internal int Index => (ushort)RequireCode();

    /// <summary>The kind of effect that has this parameter.</summary>
    public AudioEffectKind Kind => (AudioEffectKind)((RequireCode() >> 16) - 1);

    public override string ToString() => Code == 0 ? "None" : $"{Kind}[{Index}]";

    public static implicit operator AudioEffectParameterId(AudioLowPassParam parameter) =>
        At(AudioEffectKind.LowPass, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioHighPassParam parameter) =>
        At(AudioEffectKind.HighPass, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioBandPassParam parameter) =>
        At(AudioEffectKind.BandPass, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioNotchParam parameter) =>
        At(AudioEffectKind.Notch, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioLowShelfParam parameter) =>
        At(AudioEffectKind.LowShelf, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioHighShelfParam parameter) =>
        At(AudioEffectKind.HighShelf, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioPeakingParam parameter) =>
        At(AudioEffectKind.Peaking, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioGainParam parameter) =>
        At(AudioEffectKind.Gain, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioPanParam parameter) =>
        At(AudioEffectKind.Pan, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioDelayParam parameter) =>
        At(AudioEffectKind.Delay, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioCompressorParam parameter) =>
        At(AudioEffectKind.Compressor, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioLimiterParam parameter) =>
        At(AudioEffectKind.Limiter, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioGateParam parameter) =>
        At(AudioEffectKind.Gate, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioReverbParam parameter) =>
        At(AudioEffectKind.Reverb, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioConvolutionReverbParam parameter) =>
        At(AudioEffectKind.ConvolutionReverb, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioEqParam parameter) =>
        At(AudioEffectKind.Eq, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioChorusParam parameter) =>
        At(AudioEffectKind.Chorus, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioFlangerParam parameter) =>
        At(AudioEffectKind.Flanger, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioPhaserParam parameter) =>
        At(AudioEffectKind.Phaser, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioTremoloParam parameter) =>
        At(AudioEffectKind.Tremolo, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioDistortionParam parameter) =>
        At(AudioEffectKind.Distortion, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioBitcrusherParam parameter) =>
        At(AudioEffectKind.Bitcrusher, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioPitchShiftParam parameter) =>
        At(AudioEffectKind.PitchShift, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioNormalizeParam parameter) =>
        At(AudioEffectKind.Normalize, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioMultibandDynamicsParam parameter) =>
        At(AudioEffectKind.MultibandDynamics, (int)parameter);

    public static implicit operator AudioEffectParameterId(AudioHarmonizerParam parameter) =>
        At(AudioEffectKind.Harmonizer, (int)parameter);
}
