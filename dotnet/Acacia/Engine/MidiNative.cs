namespace Acacia.Engine;

internal static unsafe class MidiNative
{
    internal static string ReadText(Func<IntPtr, int, int> read)
    {
        int length = read(IntPtr.Zero, 0);
        if (length < 0) throw new InvalidOperationException(NativeErrors.Describe("MIDI metadata read failed"));
        byte[] bytes = new byte[length];
        fixed (byte* data = bytes)
            if (read((IntPtr)data, length) != length)
                throw new InvalidOperationException(NativeErrors.Describe("MIDI metadata changed while being read"));
        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    internal static int Count(int value, string operation)
    {
        if (value < 0) throw new InvalidOperationException(NativeErrors.Describe(operation));
        return value;
    }
}

internal sealed class MidiDeviceHandle : IDisposable
{
    internal object Gate { get; } = new();
    private ulong _id;
    internal MidiDeviceHandle(ulong id) => _id = id;
    internal ulong Id
    {
        get { ObjectDisposedException.ThrowIf(_id == 0, this); return _id; }
    }
    internal string Text(byte field)
    {
        ulong id = Id;
        return MidiNative.ReadText((buffer, capacity) => NativeMethods.acacia_audio_midi_device_text(id, field, buffer, capacity));
    }
    internal string? LastError()
    {
        string error = Text(2);
        return error.Length == 0 ? null : error;
    }
    internal MidiPortInfo Port(MidiDirection direction) => new(Text(0), Text(1), direction);
    internal void Close()
    {
        lock (Gate) AudioInterop.Check(NativeMethods.acacia_audio_midi_device_close(Id), "MIDI device close failed");
    }
    public void Dispose()
    {
        lock (Gate)
        {
            if (_id == 0) return;
            ulong id = _id;
            _id = 0;
            AudioInterop.Check(NativeMethods.acacia_audio_midi_device_release(id), "MIDI device release failed");
        }
    }
}
