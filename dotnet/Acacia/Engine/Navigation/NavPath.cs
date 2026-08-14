#nullable enable
using System.Numerics;

namespace Acacia.Engine.Navigation;

/// <summary>
/// Computed navigation path returned by <c>NavMesh3D.FindPath</c> and
/// related queries. Immutable; iterate <see cref="Waypoints"/> in order from
/// start to goal.
/// </summary>
public readonly struct NavPath3D
{
    /// <summary>Status code returned by the native layer when the caller buffer was too small.</summary>
    internal const int TruncatedCode = -1;

    private readonly Vector3[]? _waypoints;
    private readonly bool _isComplete;
    private readonly float _totalLength;

    internal NavPath3D(Vector3[] waypoints, bool isComplete, float totalLength)
    {
        ArgumentNullException.ThrowIfNull(waypoints);
        foreach (var waypoint in waypoints)
            NavigationGuards.RequireFinite(waypoint, nameof(waypoints));
        NavigationGuards.RequireNonNegative(totalLength, nameof(totalLength));
        _waypoints = waypoints;
        _isComplete = isComplete;
        _totalLength = totalLength;
    }

    /// <summary>An empty path. Returned when no path could be found.</summary>
    public static NavPath3D Empty => default;

    /// <summary>The ordered list of waypoints from start to goal.</summary>
    public Vector3[] Waypoints => _waypoints ?? Array.Empty<Vector3>();

    /// <summary>True when the path reaches the requested goal (false for partial paths).</summary>
    public bool IsComplete => _isComplete;

    /// <summary>Total length of the path in world units.</summary>
    public float TotalLength => _totalLength;

    /// <summary>True when this path has no waypoints.</summary>
    public bool IsEmpty => _waypoints == null || _waypoints.Length == 0;
}

/// <summary>
/// Computed 2D navigation path returned by <c>NavMesh2D.FindPath</c>.
/// Immutable; iterate <see cref="Waypoints"/> in order from start to goal.
/// </summary>
public readonly struct NavPath2D
{
    private readonly Vector2[]? _waypoints;
    private readonly bool _isComplete;
    private readonly float _totalLength;

    internal NavPath2D(Vector2[] waypoints, bool isComplete, float totalLength)
    {
        ArgumentNullException.ThrowIfNull(waypoints);
        foreach (var waypoint in waypoints)
            NavigationGuards.RequireFinite(waypoint, nameof(waypoints));
        NavigationGuards.RequireNonNegative(totalLength, nameof(totalLength));
        _waypoints = waypoints;
        _isComplete = isComplete;
        _totalLength = totalLength;
    }

    /// <summary>An empty path. Returned when no path could be found.</summary>
    public static NavPath2D Empty => default;

    /// <summary>The ordered list of waypoints from start to goal.</summary>
    public Vector2[] Waypoints => _waypoints ?? Array.Empty<Vector2>();

    /// <summary>True when the path reaches the requested goal.</summary>
    public bool IsComplete => _isComplete;

    /// <summary>Total length of the path in world units.</summary>
    public float TotalLength => _totalLength;

    /// <summary>True when this path has no waypoints.</summary>
    public bool IsEmpty => _waypoints == null || _waypoints.Length == 0;
}
