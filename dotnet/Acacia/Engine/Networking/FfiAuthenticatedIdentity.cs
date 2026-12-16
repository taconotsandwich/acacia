#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

/// <summary>
/// Atomic authenticated ACJT principal snapshot (2088 bytes, 8-byte aligned).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct FfiAuthenticatedIdentity
{
    public fixed byte Subject[16];
    public ulong IssuedAt;
    public ulong ExpiresAt;
    public ushort ClaimsLen;
    public fixed byte Pad[6];
    public fixed byte Claims[2048];
}
#endif
