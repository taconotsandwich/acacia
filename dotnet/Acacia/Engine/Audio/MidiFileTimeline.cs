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

    private MidiFileTimedInfo Read(uint index, Span<byte> destination)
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
        return MidiFileTimedInfo.FromNative(info);
    }

    public MidiFileTimedInfo ReadEvent(uint index, Span<byte> destination)
    {
        lock (_handle.Gate)
        {
            var info = Read(index, destination);
            if (info.Event.ByteCount > destination.Length)
                throw new ArgumentException("MIDI destination is too short.", nameof(destination));
            return info;
        }
    }

    public MidiFileTimedEvent GetEvent(uint index)
    {
        lock (_handle.Gate)
        {
            var info = Read(index, Span<byte>.Empty);
            byte[] bytes = new byte[checked((int)info.Event.ByteCount)];
            if (bytes.Length != 0)
                Read(index, bytes);
            return new(info.Sample, info.Track, new(info.Event, bytes));
        }
    }

    public MidiFilePlayback CreatePlayback(ulong sample) => CreatePlayback(AudioScheduledTime.AtSample(sample));

    public MidiFilePlayback CreatePlayback(AudioScheduledTime at)
    {
        lock (_handle.Gate)
        {
            var time = at.Native;
            ulong id;
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_file_playback_create(_handle.Id, time.Kind, time.Value, (IntPtr)(&id)),
                "MIDI file playback creation failed"
            );
            return new(id);
        }
    }

    public void Dispose() => _handle.Dispose();
}
