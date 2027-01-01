namespace Acacia.Engine.Audio;

/// <summary>Dispatches file events on the DSP clock when polled. Polling lateness
/// is reported; dispatch does not send device I/O or synthesize sound.</summary>
public sealed unsafe class MidiFilePlayback : IDisposable
{
    private readonly MidiHandle _handle;

    internal MidiFilePlayback(ulong id) => _handle = new(id);

    public MidiFilePlaybackStatus Status
    {
        get
        {
            lock (_handle.Gate)
            {
                FfiMidiFilePlaybackStatus value;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_file_playback_status(_handle.Id, (IntPtr)(&value)),
                    "MIDI playback status failed"
                );
                return MidiFilePlaybackStatus.FromNative(value);
            }
        }
    }

    public bool Paused
    {
        get => Status.Paused;
        set
        {
            lock (_handle.Gate)
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_file_playback_pause(_handle.Id, value ? (byte)1 : (byte)0),
                    "MIDI playback pause failed"
                );
        }
    }
    public bool Looping
    {
        get => Status.Looping;
        set
        {
            lock (_handle.Gate)
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_file_playback_loop(_handle.Id, value ? (byte)1 : (byte)0),
                    "MIDI playback loop change failed"
                );
        }
    }

    public void Seek(ulong frame)
    {
        lock (_handle.Gate)
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_file_playback_seek(_handle.Id, frame),
                "MIDI playback seek failed"
            );
    }

    public void Stop()
    {
        lock (_handle.Gate)
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_file_playback_stop(_handle.Id),
                "MIDI playback stop failed"
            );
    }

    public MidiFileTimeline GetTimeline()
    {
        lock (_handle.Gate)
        {
            ulong id;
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_file_playback_timeline(_handle.Id, (IntPtr)(&id)),
                "MIDI playback timeline failed"
            );
            return new(id);
        }
    }

    private int Read(Span<byte> destination, out FfiMidiFileDispatchInfo info)
    {
        fixed (FfiMidiFileDispatchInfo* value = &info)
        fixed (byte* data = destination)
            return MidiNative.Count(
                NativeMethods.acacia_audio_midi_file_playback_read(
                    _handle.Id,
                    (IntPtr)data,
                    destination.Length,
                    (IntPtr)value
                ),
                "MIDI playback read failed"
            );
    }

    /// <summary>Takes the next event that is due, or null when none is.</summary>
    public MidiFileDispatch? PopDue()
    {
        lock (_handle.Gate)
        {
            byte[] bytes = [];
            while (true)
            {
                // A short buffer leaves the event in place and names the size it needs.
                int result = Read(bytes, out FfiMidiFileDispatchInfo info);
                if (result == 0)
                    return null;
                int count = checked((int)info.Timed.Event.ByteCount);
                if (result == 2)
                {
                    bytes = new byte[count];
                    continue;
                }
                if (bytes.Length != count)
                    Array.Resize(ref bytes, count);
                return new(
                    info.ScheduledSample,
                    info.ActualSample,
                    info.Iteration,
                    new(info.Timed.Sample, info.Timed.Track, MidiFileEvent.FromNative(in info.Timed.Event, bytes))
                );
            }
        }
    }

    public void Dispose() => _handle.Dispose();
}
