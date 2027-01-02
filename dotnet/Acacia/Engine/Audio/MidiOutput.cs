namespace Acacia.Engine.Audio;

/// <summary>A MIDI output owned by the current world. Device sends run outside
/// the audio callback. Status.Connected confirms asynchronous open completion.</summary>
public sealed unsafe class MidiOutput : IDisposable
{
    private readonly MidiDeviceHandle _handle;
    public MidiPortInfo Port { get; }

    private MidiOutput(MidiDeviceHandle handle, MidiPortInfo port)
    {
        _handle = handle;
        Port = port;
    }

    public static MidiOutput Open(string portId, MidiQueueOptions? options = null)
    {
        MidiQueueOptions resolved = options ?? new MidiQueueOptions();
        resolved.Validate();
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(portId, nameof(portId));
        ulong id;
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_output_open(
                    (IntPtr)data,
                    bytes.Length,
                    (uint)resolved.Capacity,
                    (uint)resolved.MaxBytes,
                    (IntPtr)(&id)
                ),
                "MIDI output open failed"
            );
        var handle = new MidiDeviceHandle(id);
        try
        {
            return new(handle, handle.Port(MidiDirection.Output));
        }
        catch
        {
            handle.Dispose();
            throw;
        }
    }

    public MidiOutputStatus Status
    {
        get
        {
            lock (_handle.Gate)
            {
                FfiMidiOutputStatus value;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_output_status(_handle.Id, (IntPtr)(&value)),
                    "MIDI output status failed"
                );
                return new(
                    MidiQueueStatus.FromNative(value.Queue),
                    (long)value.Sent,
                    (long)value.Failed,
                    (value.Flags & 1) != 0,
                    (value.Flags & 2) != 0,
                    _handle.LastError()
                );
            }
        }
    }

    public MidiScheduleId Schedule(ulong sample, MidiMessage message) =>
        Schedule(new AudioScheduledTime.DspSample(sample), message);

    public MidiScheduleId Schedule(AudioScheduledTime at, MidiMessage message)
    {
        ArgumentNullException.ThrowIfNull(at);
        ArgumentNullException.ThrowIfNull(message);
        lock (_handle.Gate)
        {
            var time = at.Native;
            ulong id;
            fixed (byte* data = message.Bytes)
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_output_schedule(
                        _handle.Id,
                        time.Kind,
                        time.Value,
                        (IntPtr)data,
                        message.Bytes.Length,
                        (IntPtr)(&id)
                    ),
                    "MIDI output scheduling failed"
                );
            GC.KeepAlive(at);
            return new(id);
        }
    }

    /// <summary>Queue at the current DSP sample. Clock/session pause holds this
    /// message just like a scheduled message.</summary>
    public MidiScheduleId Send(MidiMessage message)
    {
        ArgumentNullException.ThrowIfNull(message);
        lock (_handle.Gate)
        {
            ulong id;
            fixed (byte* data = message.Bytes)
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_output_send(
                        _handle.Id,
                        (IntPtr)data,
                        message.Bytes.Length,
                        (IntPtr)(&id)
                    ),
                    "MIDI output send failed"
                );
            return new(id);
        }
    }

    /// <summary>True guarantees the message was still queued and will not be sent.</summary>
    public bool Cancel(MidiScheduleId id)
    {
        lock (_handle.Gate)
            return AudioInterop.ReadBool(
                NativeMethods.acacia_audio_midi_output_cancel(_handle.Id, id.Value),
                "MIDI output cancellation failed"
            );
    }

    public int Clear()
    {
        lock (_handle.Gate)
            return MidiNative.Count(
                NativeMethods.acacia_audio_midi_output_clear(_handle.Id),
                "MIDI output clear failed"
            );
    }

    /// <summary>Discard queued messages, wait for any in-flight send, then close the port.</summary>
    public void Close() => _handle.Close();

    public void Dispose() => _handle.Dispose();
}
