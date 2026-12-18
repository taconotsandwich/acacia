// Engine-shipped networking attributes. The source generator recognizes these
// canonical Acacia.Engine attributes; user projects should not redeclare local
// compatibility copies.

namespace Acacia.Engine.Networking;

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
