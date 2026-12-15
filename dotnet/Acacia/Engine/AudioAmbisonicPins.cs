using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal sealed class AudioAmbisonicPins : IDisposable
{
    private System.Runtime.InteropServices.GCHandle pin;
    internal IntPtr Pointer => pin.IsAllocated ? pin.AddrOfPinnedObject() : IntPtr.Zero;

    internal AudioAmbisonicPins(AudioAmbisonicOptions? value)
    {
        if (value is { } options)
            pin = System.Runtime.InteropServices.GCHandle.Alloc(new[] { options.ToNative() }, GCHandleType.Pinned);
    }

    public void Dispose()
    {
        if (pin.IsAllocated)
            pin.Free();
    }
}
