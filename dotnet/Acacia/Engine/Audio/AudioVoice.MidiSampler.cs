namespace Acacia.Engine.Audio;

public readonly partial struct AudioVoice
{
    public unsafe MidiSamplerOptions MidiSampler
    {
        get
        {
            ThrowIfInvalid();
            FfiMidiSamplerOptions value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_get_midi_sampler(Id.NativeValue, (IntPtr)(&value)),
                "MIDI sampler options read failed"
            );
            return MidiSamplerOptions.FromNative(value);
        }
    }

    public bool MidiLooping
    {
        get => MidiSampler.Looping;
        set
        {
            ThrowIfInvalid();
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_set_midi_looping(Id.NativeValue, value ? (byte)1 : (byte)0),
                "MIDI looping change failed"
            );
        }
    }

    internal unsafe MidiSamplerMonitor GetMidiSamplerMonitor()
    {
        ThrowIfInvalid();
        ulong id;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_midi_monitor_create(Id.NativeValue, (IntPtr)(&id)),
            "MIDI sampler monitor creation failed"
        );
        return new(id);
    }

    public void SendMidi(MidiMessage message, ulong sample) =>
        SendMidi(message, new AudioScheduledTime.DspSample(sample));

    public unsafe void SendMidi(MidiMessage message, AudioScheduledTime at)
    {
        ArgumentNullException.ThrowIfNull(at);
        ArgumentNullException.ThrowIfNull(message);
        ThrowIfInvalid();
        var time = at.Native;
        fixed (byte* data = message.Bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_send_midi(
                    Id.NativeValue,
                    time.Kind,
                    time.Value,
                    (IntPtr)data,
                    message.Bytes.Length
                ),
                "MIDI sampler input failed"
            );
        GC.KeepAlive(at);
    }

    public void ClearMidiMessages()
    {
        ThrowIfInvalid();
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_clear_midi_messages(Id.NativeValue),
            "MIDI input clearing failed"
        );
    }

    public void SeekMidi(ulong frame)
    {
        ThrowIfInvalid();
        AudioInterop.Check(NativeMethods.acacia_audio_voice_seek_midi(Id.NativeValue, frame), "MIDI file seek failed");
    }
}
