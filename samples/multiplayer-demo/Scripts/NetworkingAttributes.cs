// W8 multiplayer-demo: networking attribute definitions.
//
// Acacia.Engine does NOT ship `NetMessageAttribute`, `ReplicatedAttribute`,
// `ServerRpcAttribute`, `ClientRpcAttribute`, `ServerOnlyAttribute`,
// `ServerAttribute`, `ClientAttribute`, or the `RpcTarget` enum as public
// types. The `NetworkingGenerator` in `dotnet/Acacia/SourceGenerator/` looks
// these names up by simple name from the user's compilation unit, so the
// consumer (this sample) declares them locally and the generator picks
// them up. This is the same pattern Acacia.Engine.Tests uses for `Ack`
// (see `NetworkingIntegrationTests.cs` line 69-70 for the precedent).
//
// REPORT.md "API gaps" section #1 calls out that having to redeclare
// these is a real ergonomic gap for game devs.

using System;

namespace Acacia.Samples.MultiplayerDemo;

/// <summary>
/// Marks a struct as a wire-serialisable network message. The
/// <c>NetworkingGenerator</c> emits a <c>{Type}_Net</c> codec class with
/// bincode-1.3-compatible Encode / Decode helpers and a deterministic
/// <c>MessageTypeId</c> (xxh3-64 of the namespace-qualified path).
/// </summary>
[AttributeUsage(AttributeTargets.Struct | AttributeTargets.Class)]
public sealed class NetMessageAttribute : Attribute { }

/// <summary>
/// Marks a field as network-replicated. The owning script auto-gains a
/// NetworkIdentity component. <c>predict</c> opts the field into the
/// client-side prediction lane (server-authoritative with reconciliation).
/// </summary>
[AttributeUsage(AttributeTargets.Field)]
public sealed class ReplicatedAttribute : Attribute
{
    public bool Predict { get; }
    public ReplicatedAttribute(bool predict = false) { Predict = predict; }
}

/// <summary>
/// Marks a method as a server-authoritative RPC: clients call it, the
/// server executes it.
/// </summary>
[AttributeUsage(AttributeTargets.Method | AttributeTargets.Struct)]
public sealed class ServerRpcAttribute : Attribute { }

/// <summary>Where a [ClientRpc] is delivered.</summary>
public enum RpcTarget
{
    All = 0,
    Owner = 1,
    Others = 2,
    Single = 3,
}

/// <summary>
/// Marks a method as a client-side RPC: the server invokes it, every
/// receiving client executes it. <c>target</c> selects the recipient set.
/// </summary>
[AttributeUsage(AttributeTargets.Method | AttributeTargets.Struct)]
public sealed class ClientRpcAttribute : Attribute
{
    public RpcTarget Target { get; set; } = RpcTarget.All;
    public ClientRpcAttribute() { }
    public ClientRpcAttribute(RpcTarget target) { Target = target; }
}

/// <summary>
/// Class-level: this AcaciaScript runs only on the server. Lifecycle
/// callbacks (Start / Update / OnDestroy) are masked on clients.
/// </summary>
[AttributeUsage(AttributeTargets.Class)]
public sealed class ServerOnlyAttribute : Attribute { }

/// <summary>
/// Class-level: this AcaciaScript runs only on clients. (Provided for
/// symmetry; the demo does not use it but the generator recognises it.)
/// </summary>
[AttributeUsage(AttributeTargets.Class)]
public sealed class ClientOnlyAttribute : Attribute { }

/// <summary>
/// Method-level: this method must only execute on the server. Calling it
/// on a client logs a warning and is otherwise a no-op.
/// </summary>
[AttributeUsage(AttributeTargets.Method)]
public sealed class ServerAttribute : Attribute { }

/// <summary>
/// Method-level: this method must only execute on a client.
/// </summary>
[AttributeUsage(AttributeTargets.Method)]
public sealed class ClientAttribute : Attribute { }
