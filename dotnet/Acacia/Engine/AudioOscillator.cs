using System.Numerics;

namespace Acacia.Engine;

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
        if (!EnumGuards.IsDefined(Waveform)) throw new ArgumentOutOfRangeException(nameof(Waveform));
        if (!double.IsFinite(Frequency) || Frequency <= 0)
            throw new ArgumentOutOfRangeException(nameof(Frequency));
        return new FfiAudioOscillatorOptions {
            Waveform = (byte)Waveform, Frequency = Frequency, NoiseSeed = NoiseSeed,
        };
    }

    internal static AudioOscillatorOptions From(FfiAudioOscillatorOptions value) => new() {
        Waveform = (AudioWaveform)value.Waveform, Frequency = value.Frequency, NoiseSeed = value.NoiseSeed,
    };
}

public static partial class Audio
{
    /// <summary>Start a live oscillator. It runs until stopped and accepts ordinary voice effects and controls.</summary>
    public static unsafe AudioVoice PlayOscillator(AudioOscillatorOptions? oscillator = null, in AudioPlayOptions options = default)
    {
        FfiAudioOscillatorOptions generator = (oscillator ?? new AudioOscillatorOptions()).ToNative();
        AudioGuards.RequirePlayOptions(options, nameof(options));
        if (options.StartTime is { } start && start != 0 || options.Looping == true || options.LoopRegion.HasValue)
            throw new ArgumentException("Live oscillators have no clip to seek or loop.", nameof(options));
        using var scope = new AudioPlayScope(options);
        FfiAudioPlayOptions playback = scope.Value;
        uint voice;
        StatusCode status = NativeMethods.acacia_audio_play_oscillator(
            (IntPtr)(&generator), (IntPtr)(&playback), scope.SpatializerName, scope.SpatializerLength, scope.Preset,
            scope.MarkerPositions, scope.MarkerCount, scope.Concurrency, scope.MixMatrix, scope.Ambisonic,
            scope.AttenuationCurve, scope.AttenuationCurveCount, (IntPtr)(&voice));
        AudioInterop.Check(status, "Oscillator creation failed");
        return new AudioVoice(voice);
    }
}
