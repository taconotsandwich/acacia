#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiReplicationBridgeLease
{
    public ulong LeaseId;
    public ulong Peer;
    public int PayloadLen;
    public uint Reserved;
}
#endif
