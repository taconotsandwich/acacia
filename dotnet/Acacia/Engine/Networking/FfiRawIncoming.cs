#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

/// <summary>
/// Raw inbound message slot drained from a per-type inbox. Mirrors the Rust
/// <c>FfiRawIncoming</c> record (24 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal struct FfiRawIncoming
{
    public ulong From;
    public byte Channel;
    public byte Pad0;
    public byte Pad1;
    public byte Pad2;
    public uint PayloadOffset;
    public uint PayloadLen;
    public uint Reserved;
}
#endif
