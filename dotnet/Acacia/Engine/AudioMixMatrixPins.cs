using System.Runtime.InteropServices;
using PinnedHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal sealed class AudioMixMatrixPins : IDisposable
{
    private PinnedHandle gains;
    private PinnedHandle matrix;
    internal IntPtr Pointer => matrix.IsAllocated ? matrix.AddrOfPinnedObject() : IntPtr.Zero;

    internal AudioMixMatrixPins(AudioChannelMixMatrix? value)
    {
        if (value is null)
            return;
        try
        {
            gains = PinnedHandle.Alloc(value.Gains.ToArray(), GCHandleType.Pinned);
            FfiAudioMixMatrix[] descriptor =
            [
                new()
                {
                    InputChannels = (ushort)value.InputChannels,
                    OutputChannels = (ushort)value.OutputChannels,
                    Gains = gains.AddrOfPinnedObject(),
                    GainCount = (uint)value.Gains.Length,
                },
            ];
            matrix = PinnedHandle.Alloc(descriptor, GCHandleType.Pinned);
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    public void Dispose()
    {
        if (matrix.IsAllocated)
            matrix.Free();
        if (gains.IsAllocated)
            gains.Free();
    }
}
