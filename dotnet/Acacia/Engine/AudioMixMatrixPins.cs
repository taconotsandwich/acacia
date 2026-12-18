using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using PinnedHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal sealed class AudioMixMatrixPins : IDisposable
{
    private PinnedHandle _gains;
    private PinnedHandle _matrix;
    internal IntPtr Pointer => _matrix.IsAllocated ? _matrix.AddrOfPinnedObject() : IntPtr.Zero;

    internal AudioMixMatrixPins(AudioChannelMixMatrix? value)
    {
        if (value is null)
            return;
        try
        {
            _gains = PinnedHandle.Alloc(value.Gains.ToArray(), GCHandleType.Pinned);
            FfiAudioMixMatrix[] descriptor =
            [
                new()
                {
                    InputChannels = (ushort)value.InputChannels,
                    OutputChannels = (ushort)value.OutputChannels,
                    Gains = _gains.AddrOfPinnedObject(),
                    GainCount = (uint)value.Gains.Length,
                },
            ];
            _matrix = PinnedHandle.Alloc(descriptor, GCHandleType.Pinned);
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    public void Dispose()
    {
        if (_matrix.IsAllocated)
            _matrix.Free();
        if (_gains.IsAllocated)
            _gains.Free();
    }
}
