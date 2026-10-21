#nullable enable
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// 2D collider shape kinds.
/// </summary>
public enum ColliderShapeType2D : byte
{
    Circle = 0,
    Box = 1,
    Capsule = 2,
    Polygon = 3,
    Edge = 4,
}

/// <summary>
/// Base class for 2D collider components. The concrete shape is reflected by
/// <see cref="ShapeType"/>; per-shape data is accessed via the shape-specific
/// FFI getters/setters.
/// </summary>
public abstract partial class Collider2D : Component2D
{
    internal Collider2D(EntityRef entity) { Entity = entity; Transform2D = Transform2D.For(entity.Inner); }

    /// <summary>The shape type of this collider (Circle, Box, Capsule, Polygon, Edge).</summary>
    public ColliderShapeType2D ShapeType
    {
        get
        {
            unsafe
            {
                byte t;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_collider_2d_get_type(Entity.Inner, (nint)(&t)),
                    "Failed to read Collider2D.ShapeType");
                var shape = (ColliderShapeType2D)t;
                EnumGuards.ThrowIfUndefined(shape, nameof(ShapeType));
                return shape;
            }
        }
    }

    /// <summary>Local-space offset of the collider relative to the entity's transform.</summary>
    public Vector2 Offset
    {
        get
        {
            FfiColliderProps2D data = ReadProps();
            var value = new Vector2(data.Offset.X, data.Offset.Y);
            return PhysicsGuards.RequireFinite(value, nameof(Offset));
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            FfiColliderProps2D data = ReadProps();
            data.Offset = new Vec2 { X = value.X, Y = value.Y };
            WriteProps(data);
        }
    }

    /// <summary>Volumetric density used to derive mass when no explicit override is set.</summary>
    [Range(0.01f, 100f)]
    public float Density
    {
        get => PhysicsGuards.RequirePositive(ReadProps().Density, nameof(Density));
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            FfiColliderProps2D data = ReadProps();
            data.Density = value;
            WriteProps(data);
        }
    }

    /// <summary>Contact-skin radius applied to the collider for stable contact.</summary>
    [Range(0f, 0.1f)]
    public float ContactSkin
    {
        get => PhysicsGuards.RequireNonNegative(ReadProps().ContactSkin, nameof(ContactSkin));
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiColliderProps2D data = ReadProps();
            data.ContactSkin = value;
            WriteProps(data);
        }
    }

    public CollisionFilter Filter
    {
        get { var data = ReadProps(); return new(data.CollisionMembership, data.CollisionMask); }
        set
        {
            var data = ReadProps();
            data.CollisionMembership = value.Membership.Value;
            data.CollisionMask = value.Mask.Value;
            WriteProps(data);
        }
    }

    /// <summary>Whether this collider is a (non-blocking) trigger / sensor.</summary>
    public bool IsTrigger
    {
        get => PhysicsGuards.ReadBoolByte(ReadProps().IsTrigger, nameof(IsTrigger));
        set
        {
            FfiColliderProps2D data = ReadProps();
            data.IsTrigger = value ? (byte)1 : (byte)0;
            WriteProps(data);
        }
    }

    private unsafe FfiColliderProps2D ReadProps()
    {
        FfiColliderProps2D data;
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)),
            "Failed to read Collider2D properties");
        return data;
    }

    private unsafe void WriteProps(FfiColliderProps2D data)
    {
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_collider_props_2d_set(Entity.Inner, (nint)(&data)),
            "Failed to write Collider2D properties");
    }
}

/// <summary>Circle collider component for 2D physics.</summary>
public sealed partial class CircleCollider2D : Collider2D
{
    internal CircleCollider2D(EntityRef entity) : base(entity) { }

    /// <summary>Radius of the circle in world units.</summary>
    [Range(0f, 1000f)]
    public float Radius
    {
        get
        {
            unsafe
            {
                FfiCircleCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_circle_collider_2d_get(Entity.Inner, (nint)(&data)),
                    "Failed to read CircleCollider2D");
                return PhysicsGuards.RequirePositive(data.Radius, nameof(Radius));
            }
        }
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                var data = new FfiCircleCollider2D { Radius = value };
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_circle_collider_2d_set(Entity.Inner, (nint)(&data)),
                    "Failed to write CircleCollider2D");
            }
        }
    }
}

/// <summary>Axis-aligned box collider component for 2D physics.</summary>
public sealed partial class BoxCollider2D : Collider2D
{
    internal BoxCollider2D(EntityRef entity) : base(entity) { }

    /// <summary>Half-extents of the box (half width, half height) in world units.</summary>
    public Vector2 HalfExtents
    {
        get
        {
            unsafe
            {
                FfiBoxCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_box_collider_2d_get(Entity.Inner, (nint)(&data)),
                    "Failed to read BoxCollider2D");
                var value = new Vector2(data.HalfExtents.X, data.HalfExtents.Y);
                return PhysicsGuards.RequirePositive(value, nameof(HalfExtents));
            }
        }
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                var data = new FfiBoxCollider2D { HalfExtents = new Vec2 { X = value.X, Y = value.Y } };
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_box_collider_2d_set(Entity.Inner, (nint)(&data)),
                    "Failed to write BoxCollider2D");
            }
        }
    }

    /// <summary>Full size of the box (twice the half-extents).</summary>
    public Vector2 Size
    {
        get => HalfExtents * 2f;
        set => HalfExtents = PhysicsGuards.RequirePositive(value, nameof(value)) * 0.5f;
    }
}

/// <summary>Vertical (local-Y axis) capsule collider component for 2D physics.</summary>
public sealed partial class CapsuleCollider2D : Collider2D
{
    internal CapsuleCollider2D(EntityRef entity) : base(entity) { }

    /// <summary>Half the length of the capsule's straight section along the local-Y axis.</summary>
    [Range(0f, 1000f)]
    public float HalfHeight
    {
        get
        {
            unsafe
            {
                FfiCapsuleCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider_2d_get(Entity.Inner, (nint)(&data)),
                    "Failed to read CapsuleCollider2D");
                return PhysicsGuards.RequireNonNegative(data.HalfHeight, nameof(HalfHeight));
            }
        }
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            unsafe
            {
                FfiCapsuleCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider_2d_get(Entity.Inner, (nint)(&data)),
                    "Failed to read CapsuleCollider2D");
                data.HalfHeight = value;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider_2d_set(Entity.Inner, (nint)(&data)),
                    "Failed to write CapsuleCollider2D");
            }
        }
    }

    /// <summary>Radius of the capsule's hemispherical caps.</summary>
    [Range(0f, 1000f)]
    public float Radius
    {
        get
        {
            unsafe
            {
                FfiCapsuleCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider_2d_get(Entity.Inner, (nint)(&data)),
                    "Failed to read CapsuleCollider2D");
                return PhysicsGuards.RequirePositive(data.Radius, nameof(Radius));
            }
        }
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                FfiCapsuleCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider_2d_get(Entity.Inner, (nint)(&data)),
                    "Failed to read CapsuleCollider2D");
                data.Radius = value;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider_2d_set(Entity.Inner, (nint)(&data)),
                    "Failed to write CapsuleCollider2D");
            }
        }
    }
}

/// <summary>Simple convex or concave polygon collider component for 2D physics, accepting vertices in either winding.</summary>
public sealed partial class PolygonCollider2D : Collider2D
{
    internal PolygonCollider2D(EntityRef entity) : base(entity) { }

    /// <summary>Number of vertices currently stored on the polygon collider.</summary>
    public int VertexCount
    {
        get
        {
            unsafe
            {
                int count = 0;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_polygon_collider_2d_get_vertex_count(Entity.Inner, (nint)(&count)),
                    "Failed to read PolygonCollider2D.VertexCount");
                if (count < 0)
                    throw new InvalidOperationException($"{nameof(VertexCount)} returned invalid negative count {count}.");
                return count;
            }
        }
    }

    /// <summary>Read the polygon's current vertex list.</summary>
    public Vector2[] GetVertices()
    {
        int count = VertexCount;
        if (count <= 0)
            return Array.Empty<Vector2>();
        var floats = new float[count * 2];
        int written;
        unsafe
        {
            fixed (float* buf = floats)
            {
                written = NativeMethods.acacia_polygon_collider_2d_get_vertices(Entity.Inner, (nint)buf, count);
            }
        }
        if (written < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to read PolygonCollider2D vertices", StatusCode.InvalidArgument));
        if (written == 0)
            return Array.Empty<Vector2>();
        if (written > count)
            throw new InvalidOperationException($"PolygonCollider2D returned {written} vertices for reported count {count}.");
        var result = new Vector2[written];
        for (int i = 0; i < written; i++)
        {
            result[i] = new Vector2(floats[i * 2], floats[i * 2 + 1]);
            PhysicsGuards.RequireFinite(result[i], $"{nameof(GetVertices)}[{i}]");
        }
        return result;
    }

    /// <summary>Replace the polygon's vertex list with a simple convex or concave outline in either winding.</summary>
    public unsafe void SetVertices(Vector2[] vertices)
    {
        if (vertices == null)
            throw new ArgumentNullException(nameof(vertices));
        if (vertices.Length == 0)
        {
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_polygon_collider_2d_set(Entity.Inner, IntPtr.Zero, 0),
                "Failed to clear PolygonCollider2D vertices");
            return;
        }
        var floats = new float[vertices.Length * 2];
        for (int i = 0; i < vertices.Length; i++)
        {
            RuntimeReferenceGuards.RequireFinite(vertices[i], $"{nameof(vertices)}[{i}]");
            floats[i * 2] = vertices[i].X;
            floats[i * 2 + 1] = vertices[i].Y;
        }
        fixed (float* buf = floats)
        {
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_polygon_collider_2d_set(Entity.Inner, (nint)buf, vertices.Length),
                "Failed to write PolygonCollider2D vertices");
        }
    }
}

/// <summary>
/// Edge collider component for 2D physics: an open polyline with one segment
/// between each consecutive pair of points. Repeat the first point at the end
/// to close the outline.
/// </summary>
public sealed partial class EdgeCollider2D : Collider2D
{
    /// <summary>Fewest points an edge polyline needs: one segment.</summary>
    private const int MinPointCount = 2;

    internal EdgeCollider2D(EntityRef entity) : base(entity) { }

    /// <summary>Number of points currently stored on the edge polyline.</summary>
    public int PointCount
    {
        get
        {
            unsafe
            {
                int count = 0;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_edge_collider_2d_get_point_count(Entity.Inner, (nint)(&count)),
                    "Failed to read EdgeCollider2D.PointCount");
                if (count < 0)
                    throw new InvalidOperationException($"{nameof(PointCount)} returned invalid negative count {count}.");
                return count;
            }
        }
    }

    /// <summary>Read the polyline's current points, in local space.</summary>
    public Vector2[] GetPoints()
    {
        int count = PointCount;
        if (count <= 0)
            return Array.Empty<Vector2>();
        var floats = new float[count * 2];
        int written;
        unsafe
        {
            fixed (float* buf = floats)
            {
                written = NativeMethods.acacia_edge_collider_2d_get_points(Entity.Inner, (nint)buf, count);
            }
        }
        if (written < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to read EdgeCollider2D points", StatusCode.InvalidArgument));
        if (written == 0)
            return Array.Empty<Vector2>();
        if (written > count)
            throw new InvalidOperationException($"EdgeCollider2D returned {written} points for reported count {count}.");
        var result = new Vector2[written];
        for (int i = 0; i < written; i++)
        {
            result[i] = new Vector2(floats[i * 2], floats[i * 2 + 1]);
            PhysicsGuards.RequireFinite(result[i], $"{nameof(GetPoints)}[{i}]");
        }
        return result;
    }

    /// <summary>Replace the polyline's points, in local space. Needs at least two finite points.</summary>
    public unsafe void SetPoints(ReadOnlySpan<Vector2> points)
    {
        if (points.Length < MinPointCount)
            throw new ArgumentException(
                $"An edge collider needs at least {MinPointCount} points, got {points.Length}.", nameof(points));
        var floats = new float[points.Length * 2];
        for (int i = 0; i < points.Length; i++)
        {
            RuntimeReferenceGuards.RequireFinite(points[i], $"{nameof(points)}[{i}]");
            floats[i * 2] = points[i].X;
            floats[i * 2 + 1] = points[i].Y;
        }
        fixed (float* buf = floats)
        {
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_edge_collider_2d_set_points(Entity.Inner, (nint)buf, points.Length),
                "Failed to write EdgeCollider2D points");
        }
    }
}
