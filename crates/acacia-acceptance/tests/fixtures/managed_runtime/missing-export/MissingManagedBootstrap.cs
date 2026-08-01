using System.Runtime.InteropServices;

namespace Acacia.Engine;

public static class GeneratedRuntimeBootstrap
{
    // This fixture stands in for a generated bootstrap without referencing
    // Acacia.Engine, so the handshake is spelled out: version 1 plus the editor
    // capability bit. It has to satisfy the editor host's handshake check so the
    // control rejects on the missing export rather than on the ABI.
    [UnmanagedCallersOnly]
    public static int NativeVersion()
    {
        return 1 | (1 << 16);
    }
}
