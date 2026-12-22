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
/// Why a peer was disconnected. Mirrors Rust's <c>FfiDisconnectReason</c>;
/// see <c>crates/acacia-net-ffi/src/lib.rs</c>.
/// </summary>
public enum DisconnectReason : byte
{
    ClosedByPeer = 0,
    Lost = 1,
    AuthRejected = 2,
    Error = 3,
}
