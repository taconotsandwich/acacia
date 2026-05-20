#nullable enable
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// 2D collider shape kinds exposed in Stage 2. Capsule / Polygon / Edge are
/// reserved for later stages.
/// </summary>
public enum Collider2DShapeType : byte
{
    Circle = 0,
    Box = 1,
}

/// <summary>
/// Base class for 2D collider components. The concrete shape is reflected by
/// <see cref="ShapeType"/>; per-shape data is accessed via the shape-specific
/// FFI getters/setters.
/// </summary>
public abstract partial class Collider2D : Component
{
    internal Collider2D(EntityRef entity) { Entity = entity; Transform = new Transform(entity.Inner); }

    /// <summary>The shape type of this collider (Circle, Box).</summary>
    public Collider2DShapeType ShapeType
    {
        get { unsafe { byte t; NativeMethods.acacia_collider_2d_get_type(Entity.Inner, (nint)(&t)); return (Collider2DShapeType)t; } }
    }

    /// <summary>Local-space offset of the collider relative to the entity's transform.</summary>
    public Vector2 Offset
    {
        get { unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); return new Vector2(data.Offset.X, data.Offset.Y); } }
        set { unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); data.Offset = new Vec2 { X = value.X, Y = value.Y }; NativeMethods.acacia_collider_props_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Volumetric density used to derive mass when no explicit override is set.</summary>
    [Range(0.01f, 100f)]
    public float Density
    {
        get { unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); return data.Density; } }
        set { unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); data.Density = value; NativeMethods.acacia_collider_props_2d_set(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Contact-skin radius applied to the collider for stable contact.</summary>
    [Range(0f, 0.1f)]
    public float ContactSkin
    {
        get { unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); return data.ContactSkin; } }
        set { unsafe { FfiColliderProps2D data; NativeMethods.acacia_collider_props_2d_get(Entity.Inner, (nint)(&data)); data.ContactSkin = value; NativeMethods.acacia_collider_props_2d_set(Entity.Inner, (nint)(&data)); } }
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
        set => HalfExtents = value * 0.5f;
    }
}
