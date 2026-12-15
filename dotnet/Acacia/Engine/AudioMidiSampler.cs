using System.Numerics;

namespace Acacia.Engine;

public static partial class Audio
{
    public static AudioVoice PlayMidi(MidiSampleBank bank, MidiFileTimeline? timeline = null,
        MidiSamplerOptions? sampler = null, in AudioPlayOptions options = default)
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

    private static unsafe AudioVoice StartMidiNative(ulong bank, ulong timeline, FfiMidiSamplerOptions sampler,
        in AudioPlayOptions options)
    {
        using var scope = new AudioPlayScope(options);
        FfiAudioPlayOptions playback = scope.Value;
        uint voice;
        StatusCode status = NativeMethods.acacia_audio_play_midi(bank, timeline, (IntPtr)(&sampler), (IntPtr)(&playback),
            scope.SpatializerName, scope.SpatializerLength, scope.Preset, scope.MarkerPositions, scope.MarkerCount,
            scope.Concurrency, scope.MixMatrix, scope.Ambisonic, scope.AttenuationCurve, scope.AttenuationCurveCount,
            (IntPtr)(&voice));
        AudioInterop.Check(status, "MIDI sampler creation failed");
        return new AudioVoice(voice);
    }
}

public readonly partial struct AudioVoice
{
    public unsafe MidiSamplerOptions MidiSampler
    {
        get
        {
            ThrowIfInvalid();
            FfiMidiSamplerOptions value;
            AudioInterop.Check(NativeMethods.acacia_audio_voice_get_midi_sampler(Id.NativeValue, (IntPtr)(&value)),
                "MIDI sampler options read failed");
            return MidiSamplerOptions.FromNative(value);
        }
    }

    public bool MidiLooping
    {
        get => MidiSampler.Looping;
        set
        {
            ThrowIfInvalid();
            AudioInterop.Check(NativeMethods.acacia_audio_voice_set_midi_looping(Id.NativeValue, value ? (byte)1 : (byte)0),
                "MIDI looping change failed");
        }
    }

    public unsafe MidiSamplerMonitor GetMidiSamplerMonitor()
    {
        ThrowIfInvalid();
        ulong id;
        AudioInterop.Check(NativeMethods.acacia_audio_voice_midi_monitor_create(Id.NativeValue, (IntPtr)(&id)),
            "MIDI sampler monitor creation failed");
        return new(id);
    }

    public void SendMidi(MidiMessage message, ulong sample) => SendMidi(message, AudioScheduledTime.AtSample(sample));

    public unsafe void SendMidi(MidiMessage message, AudioScheduledTime at)
    {
        ArgumentNullException.ThrowIfNull(message);
        ThrowIfInvalid();
        var time = at.Native;
        fixed (byte* data = message.Bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_voice_send_midi(Id.NativeValue, time.Kind, time.Value,
                (IntPtr)data, message.Bytes.Length), "MIDI sampler input failed");
    }

    public void ClearMidiMessages()
    {
        ThrowIfInvalid();
        AudioInterop.Check(NativeMethods.acacia_audio_voice_clear_midi_messages(Id.NativeValue), "MIDI input clearing failed");
    }

    public void SeekMidi(ulong frame)
    {
        ThrowIfInvalid();
        AudioInterop.Check(NativeMethods.acacia_audio_voice_seek_midi(Id.NativeValue, frame), "MIDI file seek failed");
    }
}
