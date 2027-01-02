namespace Acacia.Engine.Audio;

public sealed unsafe class MidiFileTimeline : IDisposable
{
    private readonly MidiHandle _handle;
    internal MidiHandle Handle => _handle;

    internal MidiFileTimeline(ulong id) => _handle = new(id);

    public MidiFileTimelineInfo Info
    {
        get
        {
            lock (_handle.Gate)
            {
                FfiMidiFileTimelineInfo value;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_file_timeline_info(_handle.Id, (IntPtr)(&value)),
                    "MIDI timeline info failed"
                );
                return MidiFileTimelineInfo.FromNative(value);
            }
        }
    }

    private FfiMidiFileTimedInfo Read(uint index, Span<byte> destination)
    {
        FfiMidiFileTimedInfo info;
        fixed (byte* data = destination)
            MidiNative.Count(
                NativeMethods.acacia_audio_midi_file_timeline_event(
                    _handle.Id,
                    index,
                    (IntPtr)data,
                    destination.Length,
                    (IntPtr)(&info)
                ),
                "MIDI timeline event read failed"
            );
        return info;
    }

    public MidiFileTimedEvent GetEvent(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        lock (_handle.Gate)
        {
            FfiMidiFileTimedInfo info = Read((uint)index, Span<byte>.Empty);
            byte[] bytes = new byte[checked((int)info.Event.ByteCount)];
            if (bytes.Length != 0)
                Read((uint)index, bytes);
            return new(info.Sample, info.Track, MidiFileEvent.FromNative(in info.Event, bytes));
        }
    }

    public MidiFilePlayback CreatePlayback(ulong sample) => CreatePlayback(new AudioScheduledTime.DspSample(sample));

    public MidiFilePlayback CreatePlayback(AudioScheduledTime at)
    {
        ArgumentNullException.ThrowIfNull(at);
        lock (_handle.Gate)
        {
            var time = at.Native;
            ulong id;
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_file_playback_create(_handle.Id, time.Kind, time.Value, (IntPtr)(&id)),
                "MIDI file playback creation failed"
            );
            GC.KeepAlive(at);
            return new(id);
        }
    }

    public void Dispose() => _handle.Dispose();
}
