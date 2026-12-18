// Engine-shipped networking attributes. The source generator recognizes these
// canonical Acacia.Engine attributes; user projects should not redeclare local
// compatibility copies.

namespace Acacia.Engine.Networking;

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
