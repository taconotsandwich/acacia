namespace Acacia.Engine.Audio;

/// <summary>A bounded control-thread queue on the current audio runtime's
/// clock. Polling lateness is reported; this is not sample-accurate device I/O.</summary>
public sealed unsafe class MidiScheduler : IDisposable
{
    private readonly object _gate = new();
    private ulong _handle;

    public MidiScheduler(MidiQueueOptions? options = null)
    {
        MidiQueueOptions resolved = options ?? new MidiQueueOptions();
        resolved.Validate();
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_midi_scheduler_create(
                (uint)resolved.Capacity,
                (uint)resolved.MaxBytes,
                (IntPtr)(&handle)
            ),
            "MIDI scheduler creation failed"
        );
        _handle = handle;
    }

    private ulong Handle
    {
        get
        {
            ObjectDisposedException.ThrowIf(_handle == 0, this);
            return _handle;
        }
    }

    public MidiQueueStatus Status
    {
        get
        {
            lock (_gate)
            {
                FfiMidiQueueStatus value;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_scheduler_status(Handle, (IntPtr)(&value)),
                    "MIDI queue status failed"
                );
                return MidiQueueStatus.FromNative(value);
            }
        }
    }

    public MidiScheduleId Schedule(ulong sample, MidiMessage message) =>
        Schedule(new AudioScheduledTime.DspSample(sample), message);

    public MidiScheduleId Schedule(AudioScheduledTime at, MidiMessage message)
    {
        ArgumentNullException.ThrowIfNull(at);
        ArgumentNullException.ThrowIfNull(message);
        lock (_gate)
        {
            var time = at.Native;
            ulong id;
            fixed (byte* data = message.Bytes)
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_scheduler_schedule(
                        Handle,
                        time.Kind,
                        time.Value,
                        (IntPtr)data,
                        message.Bytes.Length,
                        (IntPtr)(&id)
                    ),
                    "MIDI scheduling failed"
                );
            GC.KeepAlive(at);
            return new(id);
        }
    }

    public bool Cancel(MidiScheduleId id)
    {
        lock (_gate)
            return AudioInterop.ReadBool(
                NativeMethods.acacia_audio_midi_scheduler_cancel(Handle, id.Value),
                "MIDI cancellation failed"
            );
    }

    public int Clear()
    {
        lock (_gate)
        {
            int count = NativeMethods.acacia_audio_midi_scheduler_clear(Handle);
            if (count < 0)
                throw AudioException.Failure("MIDI queue clear failed");
            return count;
        }
    }

    private int Read(Span<byte> destination, out FfiMidiDispatchInfo info)
    {
        FfiMidiDispatchInfo value = default;
        int length;
        fixed (byte* data = destination)
            length = NativeMethods.acacia_audio_midi_scheduler_read(
                Handle,
                (IntPtr)data,
                destination.Length,
                (IntPtr)(&value)
            );
        if (length < 0)
            throw AudioException.Failure("MIDI dispatch failed");
        info = value;
        return length;
    }

    /// <summary>Short destinations throw without consuming the due message.</summary>
    public bool TryReadDue(Span<byte> destination, out MidiDispatchInfo info)
    {
        lock (_gate)
        {
            int length = Read(destination, out var value);
            if (length > destination.Length)
                throw new ArgumentException("MIDI destination is too short.", nameof(destination));
            info = MidiDispatchInfo.FromNative(value);
            return length != 0;
        }
    }

    public MidiDispatch? PopDue()
    {
        lock (_gate)
        {
            int length = Read(Span<byte>.Empty, out _);
            if (length == 0)
                return null;
            byte[] bytes = new byte[length];
            while (true)
            {
                length = Read(bytes, out var info);
                if (length == 0)
                    return null;
                if (length > bytes.Length)
                {
                    bytes = new byte[Math.Min(MidiMessage.MaxBytes, Math.Max(length, bytes.Length * 2))];
                    continue;
                }
                if (length != bytes.Length)
                    Array.Resize(ref bytes, length);
                return new(new(info.Id), info.ScheduledSample, info.ActualSample, MidiMessage.FromNative(bytes));
            }
        }
    }

    public void Dispose()
    {
        lock (_gate)
        {
            if (_handle == 0)
                return;
            ulong handle = _handle;
            _handle = 0;
            AudioInterop.Check(NativeMethods.acacia_audio_midi_release(handle), "MIDI scheduler release failed");
        }
    }
}
