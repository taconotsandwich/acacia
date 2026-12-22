#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Connection between two 3D navmesh points that are not geometrically adjacent
/// (jumps, ladders, teleporters). Mirrors Rust's <c>OffMeshLink</c>.
/// </summary>
public readonly struct OffMeshLink : IEquatable<OffMeshLink>
{
    /// <summary>The traversal start point in world space.</summary>
    public Vector3 Start { get; }

    /// <summary>The traversal end point in world space.</summary>
    public Vector3 End { get; }

    /// <summary>Whether the link can be traversed in either direction.</summary>
    public bool Bidirectional { get; }

    /// <summary>Area for traversal cost calculation; Jump (2) by default.</summary>
    public NavAreaId Area { get; }

    /// <summary>Width of the link (agents wider than this cannot use it).</summary>
    public float Width { get; }

    /// <summary>A user-defined tag describing the link kind (e.g. "jump", "ladder").</summary>
    public string Tag { get; }

    public OffMeshLink(
        Vector3 start,
        Vector3 end,
        bool bidirectional = false,
        NavAreaId? area = null,
        float width = 0.5f,
        string tag = ""
    )
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(end, nameof(end));
        NavAreaId linkArea = area ?? new NavAreaId(2);
        NavigationGuards.RequireArea(linkArea, nameof(area));
        NavigationGuards.RequirePositive(width, nameof(width));
        ArgumentNullException.ThrowIfNull(tag);
        Start = start;
        End = end;
        Bidirectional = bidirectional;
        Area = linkArea;
        Width = width;
        Tag = tag;
    }

    public bool Equals(OffMeshLink other) =>
        Start.Equals(other.Start)
        && End.Equals(other.End)
        && Bidirectional == other.Bidirectional
        && Area == other.Area
        && Width.Equals(other.Width)
        && string.Equals(Tag, other.Tag, StringComparison.Ordinal);

    public override bool Equals(object? obj) => obj is OffMeshLink other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Start, End, Bidirectional, Area, Width, Tag);

    public static bool operator ==(OffMeshLink left, OffMeshLink right) => left.Equals(right);

    public static bool operator !=(OffMeshLink left, OffMeshLink right) => !left.Equals(right);
}
