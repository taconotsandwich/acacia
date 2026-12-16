#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

/// <summary>
/// Atomic native lifecycle snapshot. Mirrors Rust <c>FfiSessionStatus</c>
/// (24 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct FfiSessionStatus
{
    public byte Role;
    public byte State;
    public fixed byte Pad0[6];
    public ulong Generation;
    public ulong EngineEventsDropped;
}
#endif
