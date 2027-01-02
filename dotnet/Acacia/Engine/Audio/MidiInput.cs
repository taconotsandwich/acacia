namespace Acacia.Engine.Audio;

/// <summary>A bounded input owned by the current audio world. Open can be
/// asynchronous; Status.Connected confirms readiness. Dispose releases the
/// handle, and world teardown closes any remaining ports.</summary>
public sealed unsafe class MidiInput : IDisposable
{
    private readonly MidiDeviceHandle _handle;
    public MidiPortInfo Port { get; }

    private MidiInput(MidiDeviceHandle handle, MidiPortInfo port)
    {
        _handle = handle;
        Port = port;
    }

    public static MidiInput Open(string portId, MidiInputOptions? options = null)
    {
        MidiInputOptions resolved = options ?? new MidiInputOptions();
        resolved.Validate();
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(portId, nameof(portId));
        ulong id;
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_input_open(
                    (IntPtr)data,
                    bytes.Length,
                    (uint)resolved.Capacity,
                    (uint)resolved.MaxMessageBytes,
                    (IntPtr)(&id)
                ),
                "MIDI input open failed"
            );
        var handle = new MidiDeviceHandle(id);
        try
        {
            return new(handle, handle.Port(MidiDirection.Input));
        }
        catch
        {
            handle.Dispose();
            throw;
        }
    }

    public MidiInputStatus Status
    {
        get
        {
            lock (_handle.Gate)
            {
                FfiMidiInputStatus value;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_input_status(_handle.Id, (IntPtr)(&value)),
                    "MIDI input status failed"
                );
                return new(
                    MidiDecoderStatus.FromNative(value.Decoder),
                    (long)value.Dropped,
                    (int)value.Buffered,
                    (long)value.BufferedBytes,
                    (value.Flags & 1) != 0,
                    (value.Flags & 2) != 0,
                    (value.Flags & 4) != 0,
                    _handle.LastError()
                );
            }
        }
    }

    public int NextMessageBytes
    {
        get
        {
            lock (_handle.Gate)
                return MidiNative.Count(
                    NativeMethods.acacia_audio_midi_input_next_bytes(_handle.Id),
                    "MIDI input query failed"
                );
        }
    }

    private int Read(Span<byte> destination, out FfiMidiInputInfo info)
    {
        FfiMidiInputInfo value = default;
        int count;
        fixed (byte* data = destination)
            count = MidiNative.Count(
                NativeMethods.acacia_audio_midi_input_read(
                    _handle.Id,
                    (IntPtr)data,
                    destination.Length,
                    (IntPtr)(&value)
                ),
                "MIDI input read failed"
            );
        info = value;
        return count;
    }

    /// <summary>Returns null when no complete message is available. A short
    /// destination throws without consuming or writing the message.</summary>
    public MidiInputEventInfo? Read(Span<byte> destination)
    {
        lock (_handle.Gate)
        {
            int count = Read(destination, out var info);
            AudioGuards.RequireParameter(count <= destination.Length, "MIDI", "MIDI input destination is too short");
            return count == 0 ? null : MidiInputEventInfo.FromNative(info);
        }
    }

    public MidiInputEvent? Poll()
    {
        lock (_handle.Gate)
        {
            int count = NextMessageBytes;
            if (count == 0)
                return null;
            byte[] bytes = new byte[count];
            while (true)
            {
                count = Read(bytes, out var info);
                if (count == 0)
                    return null;
                if (count > bytes.Length)
                {
                    bytes = new byte[count];
                    continue;
                }
                if (count != bytes.Length)
                    Array.Resize(ref bytes, count);
                return new(MidiInputEventInfo.FromNative(info), MidiMessage.FromNative(bytes));
            }
        }
    }

    /// <summary>Stop callbacks; already buffered messages remain readable.</summary>
    public void Close() => _handle.Close();

    public void Dispose() => _handle.Dispose();
}
