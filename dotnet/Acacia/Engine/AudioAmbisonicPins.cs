using System.Runtime.InteropServices;
using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed class AudioAmbisonicPins : IDisposable
{
    private System.Runtime.InteropServices.GCHandle _pin;
    internal IntPtr Pointer => _pin.IsAllocated ? _pin.AddrOfPinnedObject() : IntPtr.Zero;

    internal AudioAmbisonicPins(AudioAmbisonicOptions? value)
    {
        if (value is { } options)
            _pin = System.Runtime.InteropServices.GCHandle.Alloc(new[] { options.ToNative() }, GCHandleType.Pinned);
    }

    public void Dispose()
    {
        if (_pin.IsAllocated)
            _pin.Free();
    }
}
