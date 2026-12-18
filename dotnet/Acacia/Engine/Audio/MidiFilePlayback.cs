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

    public MidiFileDispatchInfo? PeekDue()
    {
        lock (_handle.Gate)
        {
            FfiMidiFileDispatchInfo info;
            int result = MidiNative.Count(
                NativeMethods.acacia_audio_midi_file_playback_peek(_handle.Id, (IntPtr)(&info)),
                "MIDI playback peek failed"
            );
            return result == 0 ? null : MidiFileDispatchInfo.FromNative(info);
        }
    }

    private int Read(Span<byte> destination, out MidiFileDispatchInfo info)
    {
        FfiMidiFileDispatchInfo value = default;
        int result;
        fixed (byte* data = destination)
            result = MidiNative.Count(
                NativeMethods.acacia_audio_midi_file_playback_read(
                    _handle.Id,
                    (IntPtr)data,
                    destination.Length,
                    (IntPtr)(&value)
                ),
                "MIDI playback read failed"
            );
        info = MidiFileDispatchInfo.FromNative(value);
        return result;
    }

    /// <summary>Short buffers throw without consuming the event. Empty metadata
    /// events return true with ByteCount zero.</summary>
    public bool TryReadDue(Span<byte> destination, out MidiFileDispatchInfo info)
    {
        lock (_handle.Gate)
        {
            int result = Read(destination, out info);
            if (result == 2)
                throw new ArgumentException("MIDI destination is too short.", nameof(destination));
            return result == 1;
        }
    }

    public MidiFileDispatch? PopDue()
    {
        lock (_handle.Gate)
        {
            var pending = PeekDue();
            if (pending is null)
                return null;
            byte[] bytes = new byte[checked((int)pending.Value.Timed.Event.ByteCount)];
            while (true)
            {
                int result = Read(bytes, out var info);
                if (result == 0)
                    return null;
                if (result == 2)
                {
                    bytes = new byte[checked((int)info.Timed.Event.ByteCount)];
                    continue;
                }
                if (bytes.Length != info.Timed.Event.ByteCount)
                    Array.Resize(ref bytes, checked((int)info.Timed.Event.ByteCount));
                return new(
                    info.ScheduledSample,
                    info.ActualSample,
                    info.Iteration,
                    new(info.Timed.Sample, info.Timed.Track, new(info.Timed.Event, bytes))
                );
            }
        }
    }

    public void Dispose() => _handle.Dispose();
}
