namespace Acacia.Engine.Audio;

public static partial class Audio
{
    /// <summary>
    /// Start a live oscillator. It runs until stopped and accepts ordinary voice effects and controls.
    /// </summary>
    public static unsafe AudioVoice PlayOscillator(
        AudioOscillatorOptions? oscillator = null,
        in AudioPlayOptions options = default
    )
    {
        FfiAudioOscillatorOptions generator = (oscillator ?? new AudioOscillatorOptions()).ToNative();
        AudioGuards.RequirePlayOptions(options, nameof(options));
        AudioGuards.RequireParameter(
            !(options.StartTime is { } start && start != 0 || options.Looping == true || options.LoopRegion.HasValue),
            "oscillator",
            "live oscillators have no clip to seek or loop"
        );
        using var scope = new AudioPlayScope(options);
        FfiAudioPlayOptions playback = scope.Value;
        uint voice;
        StatusCode status = NativeMethods.acacia_audio_play_oscillator(
            (IntPtr)(&generator),
            (IntPtr)(&playback),
            scope.SpatializerName,
            scope.SpatializerLength,
            scope.Preset,
            scope.MarkerPositions,
            scope.MarkerCount,
            scope.Concurrency,
            scope.MixMatrix,
            scope.Ambisonic,
            scope.AttenuationCurve,
            scope.AttenuationCurveCount,
            (IntPtr)(&voice)
        );
        AudioInterop.Check(status, "Oscillator creation failed");
        return new AudioVoice(voice);
    }
}
