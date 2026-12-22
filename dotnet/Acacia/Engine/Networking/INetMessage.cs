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
/// Marker interface implemented by every <c>[NetMessage]</c>-attributed
/// struct. The source generator validates this marker and emits the concrete
/// <c>Encode</c>/<c>Decode</c> calls that <c>Network.Send&lt;T&gt;</c> /
/// <c>Network.OnMessage&lt;T&gt;</c> route through.
/// </summary>
public interface INetMessage { }
