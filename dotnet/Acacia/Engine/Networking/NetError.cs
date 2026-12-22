// Public managed networking API. Sugar layer over `SessionManager.Default`
// (see NetSession.cs); each call routes through the world-owned session.
//
// Authoritative spec for the C ABI this binds against:
//   crates/acacia-net-ffi/src/lib.rs
//
// NativeAOT compliance: no reflection, no MakeGenericType, no DynamicMethod.
// Generic methods like `Send<T>` are allowed because the C# source generator
// (sibling W4c agent) emits concrete instantiations at user call sites.

namespace Acacia.Engine.Networking;

/// <summary>
/// Net-side error code, mirroring <c>NetError</c> in
/// <c>crates/acacia-net/src/core/error.rs</c>. The FFI surface returns these
/// as <c>u32</c> status codes (see <c>net_status</c> in
/// <c>crates/acacia-net-ffi/src/lib.rs</c>).
/// </summary>
public enum NetError : uint
{
    None = 0,
    IO = 100,
    Codec = 101,
    Backpressure = 102,
    NotConnected = 103,
    Conflict = 104,
    Transport = 105,
    AuthRejected = 106,
    FrameTooLarge = 107,
    NetMissing = 110,
    WorldUnavailable = 111,
}
