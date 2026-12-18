// Engine-shipped networking attributes. The source generator recognizes these
// canonical Acacia.Engine attributes; user projects should not redeclare local
// compatibility copies.

namespace Acacia.Engine.Networking;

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
