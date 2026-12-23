using System.Numerics;

namespace Acacia.Engine.Physics3D;

/// <summary>
/// The geometry of a <see cref="Collider3D"/> in its local space. Shape queries such as
/// <see cref="Physics3D.ShapeCast"/> take the same shapes.
/// </summary>
public abstract record ColliderShape3D
{
    private ColliderShape3D() { }

    /// <summary>A sphere of positive radius.</summary>
    public sealed record Sphere(float Radius) : ColliderShape3D;

    /// <summary>A box with positive half extents along the local axes.</summary>
    public sealed record Box(Vector3 HalfExtents) : ColliderShape3D;

    /// <summary>
    /// A capsule along the local Y axis: a cylinder of non-negative half height capped by hemispheres of
    /// positive radius.
    /// </summary>
    public sealed record Capsule(float HalfHeight, float Radius) : ColliderShape3D;

    /// <summary>A cylinder along the local Y axis with positive half height and radius.</summary>
    public sealed record Cylinder(float HalfHeight, float Radius) : ColliderShape3D;

    /// <summary>A cone along the local Y axis with positive half height and base radius.</summary>
    public sealed record Cone(float HalfHeight, float Radius) : ColliderShape3D;

    /// <summary>The convex hull of a non-empty set of finite points.</summary>
    public sealed record ConvexHull(Vector3[] Points) : ColliderShape3D
    {
        /// <summary>Whether both hulls hold the same points in the same order.</summary>
        public bool Equals(ConvexHull? other) => other is not null && Points.AsSpan().SequenceEqual(other.Points);

        public override int GetHashCode() => Points?.Length ?? 0;
    }

    /// <summary>
    /// A triangle mesh of finite vertices. <see cref="Indices"/> is a flat triangle list: every three
    /// indices name the vertices of one triangle.
    /// </summary>
    public sealed record Mesh(Vector3[] Vertices, uint[] Indices) : ColliderShape3D
    {
        /// <summary>Whether both meshes hold the same vertices and triangles in the same order.</summary>
        public bool Equals(Mesh? other) =>
            other is not null
            && Vertices.AsSpan().SequenceEqual(other.Vertices)
            && Indices.AsSpan().SequenceEqual(other.Indices);

        public override int GetHashCode() => HashCode.Combine(Vertices?.Length ?? 0, Indices?.Length ?? 0);
    }

    /// <summary>
    /// A grid of finite heights over the local XZ plane, indexed <c>[row, column]</c>, stretched by a
    /// positive scale.
    /// </summary>
    public sealed record Heightfield(float[,] Heights, Vector3 Scale) : ColliderShape3D
    {
        /// <summary>Whether both heightfields hold the same grid of heights and the same scale.</summary>
        public bool Equals(Heightfield? other) =>
            other is not null && Scale.Equals(other.Scale) && SameHeights(Heights, other.Heights);

        public override int GetHashCode() => HashCode.Combine(Heights?.Length ?? 0, Scale);

        private static bool SameHeights(float[,]? left, float[,]? right)
        {
            if (left is null || right is null)
                return ReferenceEquals(left, right);
            if (left.GetLength(0) != right.GetLength(0) || left.GetLength(1) != right.GetLength(1))
                return false;
            for (int row = 0; row < left.GetLength(0); row++)
            for (int col = 0; col < left.GetLength(1); col++)
            {
                if (!left[row, col].Equals(right[row, col]))
                    return false;
            }
            return true;
        }
    }

    /// <summary>
    /// The scalar fields and the point, index and height buffers the native physics layer reads for this
    /// shape, after the checks the native layer applies. <paramref name="paramName"/> names the argument
    /// that carries the shape.
    /// </summary>
    internal (FfiColliderShape3D Shape, Vector3[] Points, uint[] Indices, float[] Heights) ToNative(string paramName)
    {
        var ffi = new FfiColliderShape3D();
        Vector3[] points = Array.Empty<Vector3>();
        uint[] indices = Array.Empty<uint>();
        float[] heights = Array.Empty<float>();
        switch (this)
        {
            case Sphere sphere:
                ffi.Kind = FfiColliderShapeKind3D.Sphere;
                ffi.Radius = RuntimeReferenceGuards.RequirePositive(sphere.Radius, Field(paramName, "Radius"));
                break;
            case Box box:
                ffi.Kind = FfiColliderShapeKind3D.Box;
                ffi.HalfExtents = ToVec3(
                    PhysicsGuards.RequirePositive(box.HalfExtents, Field(paramName, "HalfExtents"))
                );
                break;
            case Capsule capsule:
                ffi.Kind = FfiColliderShapeKind3D.Capsule;
                ffi.HalfHeight = RuntimeReferenceGuards.RequireNonNegative(
                    capsule.HalfHeight,
                    Field(paramName, "HalfHeight")
                );
                ffi.Radius = RuntimeReferenceGuards.RequirePositive(capsule.Radius, Field(paramName, "Radius"));
                break;
            case Cylinder cylinder:
                ffi.Kind = FfiColliderShapeKind3D.Cylinder;
                ffi.HalfHeight = RuntimeReferenceGuards.RequirePositive(
                    cylinder.HalfHeight,
                    Field(paramName, "HalfHeight")
                );
                ffi.Radius = RuntimeReferenceGuards.RequirePositive(cylinder.Radius, Field(paramName, "Radius"));
                break;
            case Cone cone:
                ffi.Kind = FfiColliderShapeKind3D.Cone;
                ffi.HalfHeight = RuntimeReferenceGuards.RequirePositive(
                    cone.HalfHeight,
                    Field(paramName, "HalfHeight")
                );
                ffi.Radius = RuntimeReferenceGuards.RequirePositive(cone.Radius, Field(paramName, "Radius"));
                break;
            case ConvexHull hull:
                ffi.Kind = FfiColliderShapeKind3D.ConvexHull;
                points = RequirePoints(hull.Points, paramName, "Points");
                break;
            case Mesh mesh:
                ffi.Kind = FfiColliderShapeKind3D.Mesh;
                points = RequirePoints(mesh.Vertices, paramName, "Vertices");
                indices = RequireTriangles(mesh.Indices, points.Length, paramName);
                break;
            case Heightfield heightfield:
                ffi.Kind = FfiColliderShapeKind3D.Heightfield;
                heights = FlattenHeights(heightfield.Heights, paramName, out int rows, out int cols);
                ffi.Rows = rows;
                ffi.Cols = cols;
                ffi.Scale = ToVec3(PhysicsGuards.RequirePositive(heightfield.Scale, Field(paramName, "Scale")));
                break;
        }
        return (ffi, points, indices, heights);
    }

    /// <summary>
    /// The shape the native physics layer reported: its scalar fields and the buffers it filled, sized
    /// by the counts it reported.
    /// </summary>
    internal static ColliderShape3D FromNative(
        in FfiColliderShape3D shape,
        Vector3[] points,
        uint[] indices,
        float[] heights
    ) =>
        shape.Kind switch
        {
            FfiColliderShapeKind3D.Sphere => new Sphere(shape.Radius),
            FfiColliderShapeKind3D.Box => new Box(ToVector3(shape.HalfExtents)),
            FfiColliderShapeKind3D.Capsule => new Capsule(shape.HalfHeight, shape.Radius),
            FfiColliderShapeKind3D.Cylinder => new Cylinder(shape.HalfHeight, shape.Radius),
            FfiColliderShapeKind3D.Cone => new Cone(shape.HalfHeight, shape.Radius),
            FfiColliderShapeKind3D.ConvexHull => new ConvexHull(points),
            FfiColliderShapeKind3D.Mesh => new Mesh(points, indices),
            FfiColliderShapeKind3D.Heightfield => new Heightfield(
                UnflattenHeights(heights, shape.Rows, shape.Cols),
                ToVector3(shape.Scale)
            ),
            _ => throw new InvalidOperationException($"Native collider shape kind {(byte)shape.Kind} is unknown."),
        };

    /// <summary>
    /// How many heights the native buffer of <paramref name="shape"/> holds: rows times columns for a
    /// heightfield, none for every other shape.
    /// </summary>
    internal static int HeightCount(in FfiColliderShape3D shape) =>
        shape.Kind == FfiColliderShapeKind3D.Heightfield ? checked(shape.Rows * shape.Cols) : 0;

    private static string Field(string paramName, string field) => $"{paramName}.{field}";

    private static Vec3 ToVec3(Vector3 value) =>
        new()
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };

    private static Vector3 ToVector3(Vec3 value) => new(value.X, value.Y, value.Z);

    private static Vector3[] RequirePoints(Vector3[]? points, string paramName, string field)
    {
        string name = Field(paramName, field);
        if (points is null || points.Length == 0)
            throw new ArgumentException($"{name} must be non-empty.", name);
        for (int i = 0; i < points.Length; i++)
            RuntimeReferenceGuards.RequireFinite(points[i], $"{name}[{i}]");
        return points;
    }

    private static uint[] RequireTriangles(uint[]? indices, int vertexCount, string paramName)
    {
        string name = Field(paramName, "Indices");
        if (indices is null || indices.Length == 0 || indices.Length % 3 != 0)
            throw new ArgumentException($"{name} must be a non-empty multiple of three.", name);
        foreach (uint index in indices)
        {
            if (index >= (uint)vertexCount)
                throw new ArgumentException($"{name} contains {index}, out of range for {vertexCount} vertices.", name);
        }
        return indices;
    }

    private static float[] FlattenHeights(float[,]? heights, string paramName, out int rows, out int cols)
    {
        string name = Field(paramName, "Heights");
        if (heights is null)
            throw new ArgumentException($"{name} must not be null.", name);
        rows = heights.GetLength(0);
        cols = heights.GetLength(1);
        if (rows == 0 || cols == 0)
            throw new ArgumentException($"{name} needs at least one row and one column.", name);
        float[] flat = new float[rows * cols];
        for (int row = 0; row < rows; row++)
        for (int col = 0; col < cols; col++)
            flat[row * cols + col] = RuntimeReferenceGuards.RequireFinite(heights[row, col], $"{name}[{row},{col}]");
        return flat;
    }

    private static float[,] UnflattenHeights(float[] heights, int rows, int cols)
    {
        var grid = new float[rows, cols];
        for (int row = 0; row < rows; row++)
        for (int col = 0; col < cols; col++)
            grid[row, col] = heights[row * cols + col];
        return grid;
    }
}
