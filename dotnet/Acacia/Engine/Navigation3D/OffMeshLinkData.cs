#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// The values of an off-mesh link apart from a node: what an agent is crossing,
/// and what a <see cref="NavMeshBuilder3D"/> takes. The default value reads as
/// a link of the <see cref="NavAreaId.Jump"/> area, 0.5 wide, with no tag.
/// </summary>
[NoRustTwin("Rust passes the OffMeshLink component itself. A C# component is a live view of its node.")]
public readonly struct OffMeshLinkData : IEquatable<OffMeshLinkData>
{
    private readonly NavAreaId? _area;
    private readonly float? _width;
    private readonly string? _tag;

    /// <summary>The traversal start point in world space.</summary>
    public Vector3 Start { get; }

    /// <summary>The traversal end point in world space.</summary>
    public Vector3 End { get; }

    /// <summary>Whether the link can be traversed in either direction.</summary>
    public bool Bidirectional { get; }

    /// <summary>Area for traversal cost calculation; <see cref="NavAreaId.Jump"/> by default.</summary>
    public NavAreaId Area => _area ?? NavAreaId.Jump;

    /// <summary>Width of the link (agents wider than this cannot use it).</summary>
    public float Width => _width ?? 0.5f;

    /// <summary>A user-defined tag describing the link kind (e.g. "jump", "ladder").</summary>
    public string Tag => _tag ?? string.Empty;

    public OffMeshLinkData(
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
        NavigationGuards.RequirePositive(width, nameof(width));
        ArgumentNullException.ThrowIfNull(tag);
        Start = start;
        End = end;
        Bidirectional = bidirectional;
        _area = area;
        _width = width;
        _tag = tag;
    }

    public bool Equals(OffMeshLinkData other) =>
        Start.Equals(other.Start)
        && End.Equals(other.End)
        && Bidirectional == other.Bidirectional
        && Area == other.Area
        && Width.Equals(other.Width)
        && string.Equals(Tag, other.Tag, StringComparison.Ordinal);

    public override bool Equals(object? obj) => obj is OffMeshLinkData other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Start, End, Bidirectional, Area, Width, Tag);

    public static bool operator ==(OffMeshLinkData left, OffMeshLinkData right) => left.Equals(right);

    public static bool operator !=(OffMeshLinkData left, OffMeshLinkData right) => !left.Equals(right);
}
