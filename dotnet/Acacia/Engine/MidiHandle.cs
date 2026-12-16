namespace Acacia.Engine;

internal sealed class MidiHandle : IDisposable
{
    internal object Gate { get; } = new();
    private ulong _id;

    internal MidiHandle(ulong id) => _id = id;

    internal ulong Id
    {
        get
        {
            ObjectDisposedException.ThrowIf(_id == 0, this);
            return _id;
        }
    }

    public void Dispose()
    {
        lock (Gate)
        {
            if (_id == 0)
                return;
            ulong id = _id;
            _id = 0;
            AudioInterop.Check(NativeMethods.acacia_audio_midi_release(id), "MIDI handle release failed");
        }
    }
}
