#nullable enable
using System;
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// 2D collider shape kinds.
/// </summary>
public enum Collider2DShapeType : byte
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
    public Collider2DShapeType ShapeType
    {
        get { unsafe { byte t; NativeMethods.acacia_collider_2d_get_type(Entity.Inner, (nint)(&t)); return (Collider2DShapeType)t; } }
    }

    /// <summary>Local-space offset of the collider relative to the entity's transform.</summary>
    public Vector2 Offset
    {
        get { unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); return new Vector2(data.Offset.X, data.Offset.Y); } }
        set { value = PhysicsGuards.RequireFinite(value, nameof(value)); unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); data.Offset = new Vec2 { X = value.X, Y = value.Y }; NativeMethods.acacia_collider_props_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Volumetric density used to derive mass when no explicit override is set.</summary>
    [Range(0.01f, 100f)]
    public float Density
    {
        get { unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); return data.Density; } }
        set { value = PhysicsGuards.RequirePositive(value, nameof(value)); unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); data.Density = value; NativeMethods.acacia_collider_props_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Contact-skin radius applied to the collider for stable contact.</summary>
    [Range(0f, 0.1f)]
    public float ContactSkin
    {
        get { unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); return data.ContactSkin; } }
        set { value = PhysicsGuards.RequireNonNegative(value, nameof(value)); unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); data.ContactSkin = value; NativeMethods.acacia_collider_props_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Whether this collider is a (non-blocking) trigger / sensor.</summary>
    public bool IsTrigger
    {
        get { unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); return data.IsTrigger != 0; } }
        set { unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); data.IsTrigger = value ? (byte)1 : (byte)0; NativeMethods.acacia_collider_props_2d_set(Entity.Inner, (nint)(&data)); } }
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
                if (NativeMethods.acacia_circle_collider_2d_get(Entity.Inner, (nint)(&data)) == StatusCode.Ok)
                    return data.Radius;
                return 0f;
            }
        }
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                var data = new FfiCircleCollider2D { Radius = value };
                NativeMethods.acacia_circle_collider_2d_set(Entity.Inner, (nint)(&data));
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
                if (NativeMethods.acacia_box_collider_2d_get(Entity.Inner, (nint)(&data)) == StatusCode.Ok)
                    return new Vector2(data.HalfExtents.X, data.HalfExtents.Y);
                return default;
            }
        }
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                var data = new FfiBoxCollider2D { HalfExtents = new Vec2 { X = value.X, Y = value.Y } };
                NativeMethods.acacia_box_collider_2d_set(Entity.Inner, (nint)(&data));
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
                if (NativeMethods.acacia_capsule_collider_2d_get(Entity.Inner, (nint)(&data)) == StatusCode.Ok)
                    return data.HalfHeight;
                return 0f;
            }
        }
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            unsafe
            {
                FfiCapsuleCollider2D data;
                NativeMethods.acacia_capsule_collider_2d_get(Entity.Inner, (nint)(&data));
                data.HalfHeight = value;
                NativeMethods.acacia_capsule_collider_2d_set(Entity.Inner, (nint)(&data));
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
                if (NativeMethods.acacia_capsule_collider_2d_get(Entity.Inner, (nint)(&data)) == StatusCode.Ok)
                    return data.Radius;
                return 0f;
            }
        }
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                FfiCapsuleCollider2D data;
                NativeMethods.acacia_capsule_collider_2d_get(Entity.Inner, (nint)(&data));
                data.Radius = value;
                NativeMethods.acacia_capsule_collider_2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }
}

/// <summary>Convex polygon collider component for 2D physics. Vertices must be supplied in counter-clockwise order.</summary>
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
                NativeMethods.acacia_polygon_collider_2d_get_vertex_count(Entity.Inner, (nint)(&count));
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
        if (written <= 0)
            return Array.Empty<Vector2>();
        var result = new Vector2[written];
        for (int i = 0; i < written; i++)
        {
            result[i] = new Vector2(floats[i * 2], floats[i * 2 + 1]);
        }
        return result;
    }

    /// <summary>Replace the polygon's vertex list. The polygon must be convex and CCW-ordered.</summary>
    public unsafe void SetVertices(Vector2[] vertices)
    {
        if (vertices == null)
            throw new ArgumentNullException(nameof(vertices));
        if (vertices.Length == 0)
        {
            NativeMethods.acacia_polygon_collider_2d_set(Entity.Inner, IntPtr.Zero, 0);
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
            NativeMethods.acacia_polygon_collider_2d_set(Entity.Inner, (nint)buf, vertices.Length);
        }
    }
}

/// <summary>Edge (line-segment) collider component for 2D physics.</summary>
public sealed partial class EdgeCollider2D : Collider2D
{
    internal EdgeCollider2D(EntityRef entity) : base(entity) { }

    /// <summary>First endpoint of the line segment, in local space.</summary>
    public Vector2 A
    {
        get
        {
            unsafe
            {
                FfiEdgeCollider2D data;
                if (NativeMethods.acacia_edge_collider_2d_get(Entity.Inner, (nint)(&data)) == StatusCode.Ok)
                    return new Vector2(data.A.X, data.A.Y);
                return default;
            }
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            unsafe
            {
                FfiEdgeCollider2D data;
                NativeMethods.acacia_edge_collider_2d_get(Entity.Inner, (nint)(&data));
                data.A = new Vec2 { X = value.X, Y = value.Y };
                NativeMethods.acacia_edge_collider_2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }

    /// <summary>Second endpoint of the line segment, in local space.</summary>
    public Vector2 B
    {
        get
        {
            unsafe
            {
                FfiEdgeCollider2D data;
                if (NativeMethods.acacia_edge_collider_2d_get(Entity.Inner, (nint)(&data)) == StatusCode.Ok)
                    return new Vector2(data.B.X, data.B.Y);
                return default;
            }
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            unsafe
            {
                FfiEdgeCollider2D data;
                NativeMethods.acacia_edge_collider_2d_get(Entity.Inner, (nint)(&data));
                data.B = new Vec2 { X = value.X, Y = value.Y };
                NativeMethods.acacia_edge_collider_2d_set(Entity.Inner, (nint)(&data));
            }
        }
    }
}
