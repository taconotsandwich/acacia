namespace Acacia.Engine;

internal sealed unsafe class MidiSamplerMonitor : IDisposable
{
    private readonly MidiHandle _handle;

    internal MidiSamplerMonitor(ulong id) => _handle = new(id);

    public MidiSamplerStatus Read()
    {
        lock (_handle.Gate)
        {
            FfiMidiSamplerStatus value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_monitor_read(_handle.Id, (IntPtr)(&value)),
                "MIDI sampler monitor read failed"
            );
            return MidiSamplerStatus.FromNative(value);
        }
    }

    public void Dispose() => _handle.Dispose();
}
