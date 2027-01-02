using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using PinnedHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal sealed class AudioConcurrencyPins : IDisposable
{
    private readonly List<PinnedHandle> _pins = [];
    internal IntPtr Pointer { get; private set; }

    internal AudioConcurrencyPins(AudioConcurrencyOptions? options)
    {
        if (options is not { } value)
            return;
        try
        {
            byte[][] names = value.CopyNames();
            var groups = new FfiAudioConcurrencyGroup[names.Length];
            for (int i = 0; i < names.Length; i++)
                groups[i] = new FfiAudioConcurrencyGroup { Name = Pin(names[i]), Length = (uint)names[i].Length };
            Pointer = Pin(
                new[]
                {
                    new FfiAudioConcurrencyOptions
                    {
                        Groups = groups.Length == 0 ? IntPtr.Zero : Pin(groups),
                        GroupCount = (uint)groups.Length,
                        Owner = value.Owner?.Value ?? 0,
                        ProtectFromStealing = value.Protected ? (byte)1 : (byte)0,
                    },
                }
            );
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    private IntPtr Pin<T>(T[] values)
        where T : struct
    {
        PinnedHandle handle = PinnedHandle.Alloc(values, GCHandleType.Pinned);
        _pins.Add(handle);
        return handle.AddrOfPinnedObject();
    }

    public void Dispose()
    {
        foreach (PinnedHandle handle in _pins)
            handle.Free();
        _pins.Clear();
        Pointer = IntPtr.Zero;
    }
}
