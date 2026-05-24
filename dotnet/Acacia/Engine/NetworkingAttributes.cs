// Engine-shipped networking attributes.
//
// Before W8.5 the engine looked these names up by simple name from the user's
// compilation unit (see NetworkingGenerator.cs::ClassifyAttribute). Every
// greenfield game project had to redeclare the same eight attributes locally;
// see samples/multiplayer-demo/REPORT.md "API gap #4" for the dogfood case.
//
// W8.5 fix A6: ship the canonical definitions inside `Acacia.Engine` so user
// projects no longer need them. The source generator's name-based lookup
// (NetworkingGenerator.cs `name == "NetMessageAttribute" || name == "NetMessage"`)
// matches the engine-shipped attribute *and* any user-shipped fallback, so
// pre-existing samples and the test fixture continue to compile.

using System;

namespace Acacia.Engine;

/// <summary>
/// Marks a struct (or class) as a wire-serialisable network message.
/// The <c>NetworkingGenerator</c> emits a <c>{Type}_Net</c> codec class with
/// bincode-1.3-compatible Encode / Decode helpers and a deterministic
/// <c>MessageTypeId</c> (xxh3-64 of the namespace-qualified path).
/// </summary>
/// <remarks>
/// Stable-tier per <c>the design notes</c>. Param name "Channel"
/// is Stable.
/// </remarks>
[AttributeUsage(AttributeTargets.Struct | AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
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

    public ReplicatedAttribute(bool predict = false)
    {
        Predict = predict;
    }
}

/// <summary>
/// Marks a method as a server-authoritative RPC: clients call it, the
/// server executes it. May also be applied to a struct type to declare a
/// strongly-typed payload struct usable as a <c>[ServerRpc]</c> argument.
/// </summary>
[AttributeUsage(AttributeTargets.Method | AttributeTargets.Struct, AllowMultiple = false, Inherited = false)]
public sealed class ServerRpcAttribute : Attribute { }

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
