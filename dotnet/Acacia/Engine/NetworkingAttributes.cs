// Engine-shipped networking attributes. The source generator recognizes these
// canonical Acacia.Engine attributes; user projects should not redeclare local
// compatibility copies.

using Acacia.Engine.Networking;

namespace Acacia.Engine;

/// <summary>
/// Marks a struct as a wire-serialisable network message.
/// The <c>NetworkingGenerator</c> emits a <c>{Type}_Net</c> codec class with
/// postcard-compatible Encode / Decode helpers and a deterministic
/// <c>MessageTypeId</c> (xxh64 of the canonical type name, e.g. <c>Game.Combat.RequestFire</c>).
/// </summary>
/// <remarks>
/// Stable-tier per <c>the design notes</c>. Param name "Channel"
/// is Stable. Only struct payloads are valid for generated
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

/// <summary>
/// Marks a field as network-replicated. The owning script auto-gains a
/// <c>NetworkIdentity</c> component. <c>predict</c> opts the field into the
/// client-side prediction lane (server-authoritative with reconciliation).
/// </summary>
[AttributeUsage(AttributeTargets.Field, AllowMultiple = false, Inherited = false)]
public sealed class ReplicatedAttribute : Attribute
{
    /// <summary>True when the field should participate in client-side prediction.</summary>
    public bool Predict { get; }

    /// <summary>Blend fixed float, vector, and quaternion fields between authority snapshots.</summary>
    public bool Interpolate { get; }

    public ReplicatedAttribute(bool predict = false, bool interpolate = false)
    {
        Predict = predict;
        Interpolate = interpolate;
    }
}

/// <summary>
/// Marks a method as a server-authoritative RPC: clients call it, the
/// server executes it. May also be applied to a struct type to declare a
/// strongly-typed payload struct usable as a <c>[ServerRpc]</c> argument.
/// </summary>
[AttributeUsage(AttributeTargets.Method | AttributeTargets.Struct, AllowMultiple = false, Inherited = false)]
public sealed class ServerRpcAttribute : Attribute
{
    public bool RequireOwner { get; set; } = true;
    public bool Predict { get; set; }
}

[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class NetworkContractAttribute(string name) : Attribute
{
    public string Name { get; } = name;
}

/// <summary>Where a <c>[ClientRpc]</c> is delivered.</summary>
/// <remarks>
/// W8.5: promoted from Tentative to Stable. All four variants are part of the
/// stable surface.
/// </remarks>
public enum RpcTarget
{
    /// <summary>Send to every currently-known connection.</summary>
    All = 0,
    /// <summary>Send to the connection owning the originating entity.</summary>
    Owner = 1,
    /// <summary>Send to every connection except the owner.</summary>
    Others = 2,
    /// <summary>Send to a single connection passed at the call site.</summary>
    Single = 3,
    Observers = 4,
}

/// <summary>
/// Marks a method as a client-side RPC: the server invokes it, every
/// receiving client executes it. <c>Target</c> selects the recipient set.
/// </summary>
[AttributeUsage(AttributeTargets.Method | AttributeTargets.Struct, AllowMultiple = false, Inherited = false)]
public sealed class ClientRpcAttribute : Attribute
{
    /// <summary>Default routing target. Stable.</summary>
    public RpcTarget Target { get; set; } = RpcTarget.All;

    public ClientRpcAttribute() { }

    public ClientRpcAttribute(RpcTarget target)
    {
        Target = target;
    }
}

/// <summary>
/// Class-level: this AcaciaScript runs only on the server. Lifecycle
/// callbacks (Start / Update / OnDestroy) are masked on clients.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class ServerOnlyAttribute : Attribute { }

/// <summary>
/// Class-level: this AcaciaScript runs only on clients.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class ClientOnlyAttribute : Attribute { }

/// <summary>
/// Method-level: this method must only execute on the server. Calling it
/// on a client logs a warning and is otherwise a no-op.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false, Inherited = false)]
public sealed class ServerAttribute : Attribute { }

/// <summary>
/// Method-level: this method must only execute on a client.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false, Inherited = false)]
public sealed class ClientAttribute : Attribute { }
