namespace Acacia.Engine.Audio;

public static partial class Audio
{
    public static unsafe AudioVoice PlayGranular(
        AudioClipAsset sound,
        AudioGranularOptions? granular = null,
        in AudioPlayOptions options = default
    )
    {
        FfiAudioGranularOptions generator = (granular ?? new AudioGranularOptions()).ToNative();
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        AudioGuards.RequirePlayOptions(options, nameof(options));
        AudioGuards.RequireParameter(
            !(options.StartTime is { } start && start != 0 || options.Looping == true || options.LoopRegion.HasValue),
            "granular",
            "use granular looping and seek controls"
        );
        using var scope = new AudioPlayScope(options);
        FfiAudioPlayOptions playback = scope.Value;
        uint voice;
        StatusCode status = NativeMethods.acacia_audio_play_granular(
            sound.Handle,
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
        AudioInterop.Check(status, "Granular creation failed");
        return new AudioVoice(voice);
    }
}
