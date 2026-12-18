namespace Acacia.Engine.Audio;

public static partial class Audio
{
    public static AudioVoice PlayMidi(
        MidiSampleBank bank,
        MidiFileTimeline? timeline = null,
        MidiSamplerOptions? sampler = null,
        in AudioPlayOptions options = default
    )
    {
        ArgumentNullException.ThrowIfNull(bank);
        var native = (sampler ?? new MidiSamplerOptions()).ToNative();
        if (timeline is null && native.Looping != 0)
            throw new ArgumentException("Looping requires a MIDI file timeline.", nameof(sampler));
        AudioGuards.RequirePlayOptions(options, nameof(options));
        if (options.StartTime is { } start && start != 0 || options.Looping == true || options.LoopRegion.HasValue)
            throw new ArgumentException("Use MIDI looping and seek controls.", nameof(options));
        lock (bank.Handle.Gate)
        {
            if (timeline is not null)
            {
                lock (timeline.Handle.Gate)
                    return StartMidiNative(bank.Handle.Id, timeline.Handle.Id, native, options);
            }
            return StartMidiNative(bank.Handle.Id, 0, native, options);
        }
    }

    private static unsafe AudioVoice StartMidiNative(
        ulong bank,
        ulong timeline,
        FfiMidiSamplerOptions sampler,
        in AudioPlayOptions options
    )
    {
        using var scope = new AudioPlayScope(options);
        FfiAudioPlayOptions playback = scope.Value;
        uint voice;
        StatusCode status = NativeMethods.acacia_audio_play_midi(
            bank,
            timeline,
            (IntPtr)(&sampler),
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
        AudioInterop.Check(status, "MIDI sampler creation failed");
        return new AudioVoice(voice);
    }
}
