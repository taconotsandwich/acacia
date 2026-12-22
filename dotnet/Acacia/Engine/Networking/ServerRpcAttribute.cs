// Engine-shipped networking attributes. The source generator recognizes these
// canonical Acacia.Engine attributes; user projects should not redeclare local
// compatibility copies.

namespace Acacia.Engine.Networking;

/// <summary>
/// Marks a method as a server-authoritative RPC: clients call it, the
/// server executes it.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false, Inherited = false)]
public sealed class ServerRpcAttribute : Attribute
{
    public bool RequireOwner { get; set; } = true;
    public bool Predict { get; set; }
}
