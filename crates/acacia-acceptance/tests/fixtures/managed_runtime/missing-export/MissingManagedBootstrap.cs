using System.Runtime.InteropServices;

namespace Acacia.Engine;

public static class GeneratedRuntimeBootstrap
{
    // Pass the editor host handshake so the control reaches the missing export.
    [UnmanagedCallersOnly]
    public static int NativeVersion()
    {
        return ManagedAbi.Version | ManagedAbi.EditorCapability;
    }
}
