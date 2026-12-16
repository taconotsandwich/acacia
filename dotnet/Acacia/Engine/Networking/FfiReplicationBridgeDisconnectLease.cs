#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiReplicationBridgeDisconnectLease
{
    public ulong RequestId;
    public ulong Peer;
}
#endif
