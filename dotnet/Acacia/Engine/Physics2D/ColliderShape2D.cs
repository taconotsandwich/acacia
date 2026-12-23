using System.Numerics;

namespace Acacia.Engine.Physics2D;

/// <summary>
/// The geometry of a <see cref="Collider2D"/> in its local space. The shape queries of
/// <see cref="Physics2D"/> take the same shapes.
/// </summary>
public abstract record ColliderShape2D
{
    // A polygon outlines at least one triangle; an edge chain joins at least two points.
    private const int PolygonMinVertices = 3;
    private const int EdgeMinPoints = 2;

    private ColliderShape2D() { }

    /// <summary>A circle of positive radius.</summary>
    public sealed record Circle(float Radius) : ColliderShape2D;

    /// <summary>A box with positive half extents along the local axes.</summary>
    public sealed record Box(Vector2 HalfExtents) : ColliderShape2D;

    /// <summary>
    /// A capsule along the local Y axis: a segment of non-negative half height capped by half circles of
    /// positive radius.
    /// </summary>
    public sealed record Capsule(float HalfHeight, float Radius) : ColliderShape2D;

    /// <summary>
    /// A solid simple polygon outlined by at least three finite vertices. An outline that intersects itself
    /// or has no area builds no collision shape.
    /// </summary>
    public sealed record Polygon(Vector2[] Vertices) : ColliderShape2D
    {
        /// <summary>Whether both polygons hold the same vertices in the same order.</summary>
        public bool Equals(Polygon? other) => other is not null && Vertices.AsSpan().SequenceEqual(other.Vertices);

        public override int GetHashCode() => Vertices?.Length ?? 0;
    }

    /// <summary>An open chain of line segments through at least two finite points.</summary>
    public sealed record Edge(Vector2[] Points) : ColliderShape2D
    {
        /// <summary>Whether both edges hold the same points in the same order.</summary>
        public bool Equals(Edge? other) => other is not null && Points.AsSpan().SequenceEqual(other.Points);

        public override int GetHashCode() => Points?.Length ?? 0;
    }

    /// <summary>
    /// The scalar fields and the point buffer the native physics layer reads for this shape, after the
    /// checks the native layer applies. <paramref name="paramName"/> names the argument that carries the
    /// shape.
    /// </summary>
    internal (FfiColliderShape2D Shape, Vector2[] Points) ToNative(string paramName)
    {
        var ffi = new FfiColliderShape2D();
        Vector2[] points = Array.Empty<Vector2>();
        switch (this)
        {
            case Circle circle:
                ffi.Kind = FfiColliderShapeKind2D.Circle;
                ffi.Radius = RuntimeReferenceGuards.RequirePositive(circle.Radius, Field(paramName, "Radius"));
                break;
            case Box box:
                ffi.Kind = FfiColliderShapeKind2D.Box;
                Vector2 halfExtents = PhysicsGuards.RequirePositive(box.HalfExtents, Field(paramName, "HalfExtents"));
                ffi.HalfExtents = new Vec2 { X = halfExtents.X, Y = halfExtents.Y };
                break;
            case Capsule capsule:
                ffi.Kind = FfiColliderShapeKind2D.Capsule;
                ffi.HalfHeight = RuntimeReferenceGuards.RequireNonNegative(
                    capsule.HalfHeight,
                    Field(paramName, "HalfHeight")
                );
                ffi.Radius = RuntimeReferenceGuards.RequirePositive(capsule.Radius, Field(paramName, "Radius"));
                break;
            case Polygon polygon:
                ffi.Kind = FfiColliderShapeKind2D.Polygon;
                points = RequirePoints(polygon.Vertices, PolygonMinVertices, paramName, "Vertices");
                break;
            case Edge edge:
                ffi.Kind = FfiColliderShapeKind2D.Edge;
                points = RequirePoints(edge.Points, EdgeMinPoints, paramName, "Points");
                break;
        }
        return (ffi, points);
    }

    /// <summary>
    /// The shape the native physics layer reported: its scalar fields and the point buffer it filled,
    /// sized by the count it reported.
    /// </summary>
    internal static ColliderShape2D FromNative(in FfiColliderShape2D shape, Vector2[] points) =>
        shape.Kind switch
        {
            FfiColliderShapeKind2D.Circle => new Circle(shape.Radius),
            FfiColliderShapeKind2D.Box => new Box(new Vector2(shape.HalfExtents.X, shape.HalfExtents.Y)),
            FfiColliderShapeKind2D.Capsule => new Capsule(shape.HalfHeight, shape.Radius),
            FfiColliderShapeKind2D.Polygon => new Polygon(points),
            FfiColliderShapeKind2D.Edge => new Edge(points),
            _ => throw new InvalidOperationException($"Native collider shape kind {(byte)shape.Kind} is unknown."),
        };

    private static string Field(string paramName, string field) => $"{paramName}.{field}";

    private static Vector2[] RequirePoints(Vector2[]? points, int minimum, string paramName, string field)
    {
        string name = Field(paramName, field);
        if (points is null || points.Length < minimum)
            throw new ArgumentException($"{name} needs at least {minimum} points.", name);
        for (int i = 0; i < points.Length; i++)
            RuntimeReferenceGuards.RequireFinite(points[i], $"{name}[{i}]");
        return points;
    }
}
