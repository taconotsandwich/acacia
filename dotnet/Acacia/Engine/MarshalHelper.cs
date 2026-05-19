using System.ComponentModel;

namespace Acacia.Engine;

/// <summary>
/// GCHandle allocation and retrieval for managed script instances.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class MarshalHelper
{
    /// <summary>Allocate a GCHandle for a behaviour and return its integer value.</summary>
    public static ulong Alloc(AcaciaScript behaviour)
    {
        var handle = System.Runtime.InteropServices.GCHandle.Alloc(behaviour);
        return (ulong)System.Runtime.InteropServices.GCHandle.ToIntPtr(handle);
    }

    /// <summary>Retrieve the behaviour from a GCHandle integer value.</summary>
    public static AcaciaScript? GetBehaviour(ulong handleValue)
    {
        if (handleValue == 0) return null;
        var handle = System.Runtime.InteropServices.GCHandle.FromIntPtr((IntPtr)handleValue);
        return handle.Target as AcaciaScript;
    }

    /// <summary>Free a GCHandle by its integer value.</summary>
    public static void Free(ulong handleValue)
    {
        if (handleValue == 0) return;
        var handle = System.Runtime.InteropServices.GCHandle.FromIntPtr((IntPtr)handleValue);
        handle.Free();
    }
}
