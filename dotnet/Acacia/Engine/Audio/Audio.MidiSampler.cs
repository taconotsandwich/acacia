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
        AudioGuards.RequireParameter(
            timeline is not null || native.Looping == 0,
            "MIDI sampler",
            "looping requires a MIDI file with positive duration"
        );
        AudioGuards.RequirePlayOptions(options, nameof(options));
        AudioGuards.RequireParameter(
            !(options.StartTime is { } start && start != 0 || options.Looping == true || options.LoopRegion.HasValue),
            "MIDI sampler",
            "use MIDI timeline controls for seek and looping"
        );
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
