#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;
using Acacia.Engine.Navigation3D;

namespace Acacia.Engine;

/// <summary>
/// Snapshot of the off-mesh link an agent is currently traversing. Returned
/// from <see cref="NavMeshAgent3D.CurrentOffMeshLink"/>.
/// </summary>
public readonly struct OffMeshLinkData
{
    /// <summary>The traversal start point in world space.</summary>
    public Vector3 StartPosition { get; }

    /// <summary>The traversal end point in world space.</summary>
    public Vector3 EndPosition { get; }

    /// <summary>A user-defined tag describing the link kind (e.g. "Jump", "Ladder").</summary>
    public string Tag { get; }

    /// <summary>Whether the link can be traversed in either direction.</summary>
    public bool IsBidirectional { get; }

    internal OffMeshLinkData(Vector3 start, Vector3 end, string tag, bool bidirectional)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(end, nameof(end));
        ArgumentNullException.ThrowIfNull(tag);
        StartPosition = start;
        EndPosition = end;
        Tag = tag;
        IsBidirectional = bidirectional;
    }
}
