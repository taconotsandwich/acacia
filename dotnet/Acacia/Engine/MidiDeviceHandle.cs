using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed class MidiDeviceHandle : IDisposable
{
    internal object Gate { get; } = new();
    private ulong _id;

    internal MidiDeviceHandle(ulong id) => _id = id;

    internal ulong Id
    {
        get
        {
            ObjectDisposedException.ThrowIf(_id == 0, this);
            return _id;
        }
    }

    internal string Text(byte field)
    {
        ulong id = Id;
        return MidiNative.ReadText(
            (buffer, capacity) => NativeMethods.acacia_audio_midi_device_text(id, field, buffer, capacity)
        );
    }

    internal string? LastError()
    {
        string error = Text(2);
        return error.Length == 0 ? null : error;
    }

    internal MidiPortInfo Port(MidiDirection direction) => new(Text(0), Text(1), direction);

    internal void Close()
    {
        lock (Gate)
            AudioInterop.Check(NativeMethods.acacia_audio_midi_device_close(Id), "MIDI device close failed");
    }

    public void Dispose()
    {
        lock (Gate)
        {
            if (_id == 0)
                return;
            ulong id = _id;
            _id = 0;
            AudioInterop.Check(NativeMethods.acacia_audio_midi_device_release(id), "MIDI device release failed");
        }
    }
}
