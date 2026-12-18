#nullable enable
using System.Numerics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics2D;

/// <summary>
/// Base class for 2D collider components. The concrete shape is reflected by
/// <see cref="ShapeType"/>; per-shape data is accessed via the shape-specific
/// FFI getters/setters.
/// </summary>
public abstract partial class Collider2D : Component2D
{
    internal Collider2D(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }

    /// <summary>The shape type of this collider (Circle, Box, Capsule, Polygon, Edge).</summary>
    public ColliderShapeType2D ShapeType
    {
        get
        {
            unsafe
            {
                byte t;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_collider2d_get_type(Entity.Inner, (nint)(&t)),
                    "Failed to read Collider2D.ShapeType"
                );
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
        get
        {
            var data = ReadProps();
            return new(data.CollisionMembership, data.CollisionMask);
        }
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
            NativeMethods.acacia_collider_props2d_get(Entity.Inner, (nint)(&data)),
            "Failed to read Collider2D properties"
        );
        return data;
    }

    private unsafe void WriteProps(FfiColliderProps2D data)
    {
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_collider_props2d_set(Entity.Inner, (nint)(&data)),
            "Failed to write Collider2D properties"
        );
    }
}
