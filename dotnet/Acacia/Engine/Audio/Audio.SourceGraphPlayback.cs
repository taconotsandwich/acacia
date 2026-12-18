namespace Acacia.Engine.Audio;

public static partial class Audio
{
    public static unsafe AudioVoice Play(AudioSourceGraph graph, in AudioPlayOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(graph);
        AudioGuards.RequirePlayOptions(options, nameof(options));
        if (options.StartTime is { } start && start != 0 || options.Looping == true || options.LoopRegion.HasValue)
            throw new ArgumentException(
                "Source graph playback does not support clip seek or loop options.",
                nameof(options)
            );
        using var scope = new AudioPlayScope(options);
        FfiAudioPlayOptions playback = scope.Value;
        ulong handle = graph.Handle;
        uint voice;
        StatusCode status = NativeMethods.acacia_audio_play_source_graph(
            handle,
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
        GC.KeepAlive(graph);
        AudioInterop.Check(status, "Source graph playback failed");
        return new AudioVoice(voice);
    }
}
