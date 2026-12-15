using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiNetworkInputAck
{
    public ulong SnapshotSequence;
    public ulong Sequence;
    public ulong ServerTick;
    public ulong Valid;
}
