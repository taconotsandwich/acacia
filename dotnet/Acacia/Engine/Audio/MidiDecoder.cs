namespace Acacia.Engine.Audio;

/// <summary>Incremental MIDI 1.0 decoding. Callback bytes are borrowed until
/// the callback returns. Running status, fragmented SysEx and interleaved
/// real-time messages survive Push boundaries.</summary>
public sealed unsafe class MidiDecoder : IDisposable
{
    private readonly object _gate = new();
    private readonly byte[] _buffer;
    private ulong _handle;
    private bool _pushing;

    public MidiDecoder(int maxMessageBytes = 4096)
    {
        AudioGuards.RequireParameter(
            maxMessageBytes >= 3 && maxMessageBytes <= MidiMessage.MaxBytes,
            "MIDI",
            "decoder capacity must be 3..=1048576 bytes"
        );
        _buffer = new byte[maxMessageBytes];
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_midi_decoder_create((uint)maxMessageBytes, (IntPtr)(&handle)),
            "MIDI decoder creation failed"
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

    private void RequireIdle()
    {
        if (_pushing)
            throw new InvalidOperationException("A MIDI decoder cannot be changed from its message callback.");
    }

    public MidiDecoderStatus Status
    {
        get
        {
            lock (_gate)
            {
                FfiMidiDecoderStatus value;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_decoder_status(Handle, (IntPtr)(&value)),
                    "MIDI decoder status failed"
                );
                return MidiDecoderStatus.FromNative(value);
            }
        }
    }

    public void Push(ReadOnlySpan<byte> bytes, MidiMessageHandler emit)
    {
        ArgumentNullException.ThrowIfNull(emit);
        lock (_gate)
        {
            RequireIdle();
            ulong handle = Handle;
            _pushing = true;
            try
            {
                fixed (byte* output = _buffer)
                {
                    while (!bytes.IsEmpty)
                    {
                        FfiMidiDecodeResult result;
                        fixed (byte* input = bytes)
                            AudioInterop.Check(
                                NativeMethods.acacia_audio_midi_decoder_read(
                                    handle,
                                    (IntPtr)input,
                                    bytes.Length,
                                    (IntPtr)output,
                                    _buffer.Length,
                                    (IntPtr)(&result)
                                ),
                                "MIDI decoding failed"
                            );
                        if (result.Consumed == 0 || result.Consumed > bytes.Length || result.ByteCount > _buffer.Length)
                            throw new InvalidOperationException("Invalid MIDI decoder response.");
                        bytes = bytes[(int)result.Consumed..];
                        if (result.ByteCount != 0)
                            emit(_buffer.AsSpan(0, (int)result.ByteCount));
                    }
                }
            }
            finally
            {
                _pushing = false;
            }
        }
    }

    public void Reset()
    {
        lock (_gate)
        {
            RequireIdle();
            AudioInterop.Check(NativeMethods.acacia_audio_midi_decoder_reset(Handle), "MIDI decoder reset failed");
        }
    }

    public void Dispose()
    {
        lock (_gate)
        {
            RequireIdle();
            if (_handle == 0)
                return;
            ulong handle = _handle;
            _handle = 0;
            AudioInterop.Check(NativeMethods.acacia_audio_midi_release(handle), "MIDI decoder release failed");
        }
    }
}
