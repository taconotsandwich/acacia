using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Acacia.Engine.Input;
using PinnedHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

internal sealed class AudioGraphClipScope : IDisposable
{
    private readonly List<PinnedHandle> _pins = new();
    internal FfiAudioGraphClip[] Bindings { get; }

    internal AudioGraphClipScope(IReadOnlyDictionary<string, AudioClipAsset>? clips)
    {
        Bindings = new FfiAudioGraphClip[clips?.Count ?? 0];
        try
        {
            int index = 0;
            if (clips is not null)
                foreach (var (key, clip) in clips)
                {
                    ArgumentNullException.ThrowIfNull(clip);
                    byte[] utf8 = RuntimeReferenceGuards.StrictUtf8.GetBytes(key);
                    var pin = PinnedHandle.Alloc(utf8, GCHandleType.Pinned);
                    _pins.Add(pin);
                    Bindings[index++] = new()
                    {
                        Key = pin.AddrOfPinnedObject(),
                        KeyLength = (uint)utf8.Length,
                        Handle = clip.Handle,
                    };
                }
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    public void Dispose()
    {
        foreach (var pin in _pins)
            pin.Free();
        _pins.Clear();
    }
}
