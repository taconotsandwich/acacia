// Engine-shipped networking attributes. The source generator recognizes these
// canonical Acacia.Engine attributes; user projects should not redeclare local
// compatibility copies.

using Acacia.Engine.Networking;

namespace Acacia.Engine.Networking;

/// <summary>
/// Marks a struct as a wire-serialisable network message.
/// The <c>NetworkingGenerator</c> emits a <c>{Type}_Net</c> codec class with
/// postcard-compatible Encode / Decode helpers and a deterministic
/// <c>MessageTypeId</c> (xxh64 of the canonical type name, e.g. <c>Game.Combat.RequestFire</c>).
/// </summary>
/// <remarks>
/// Param name "Channel" is Stable. Only struct payloads are valid for generated
/// <c>Network.Send&lt;T&gt;</c> / <c>Network.OnMessage&lt;T&gt;</c> registration.
/// </remarks>
[AttributeUsage(AttributeTargets.Struct, AllowMultiple = false, Inherited = false)]
public sealed class NetMessageAttribute : Attribute
{
    /// <summary>
    /// Default channel used when <c>Network.Send&lt;T&gt;</c> does not specify one.
    /// Defaults to <see cref="ChannelKind.ReliableOrdered"/>. Stable.
    /// </summary>
    public ChannelKind Channel { get; set; } = ChannelKind.ReliableOrdered;
}
