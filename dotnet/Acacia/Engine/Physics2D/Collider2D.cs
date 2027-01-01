#nullable enable
using System.Numerics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics2D;

/// <summary>The collision shape and surface properties of a 2D entity.</summary>
public sealed partial class Collider2D : Component2D
{
    internal Collider2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>The geometry of this collider in its local space.</summary>
    /// <exception cref="ArgumentNullException">The value is null.</exception>
    /// <exception cref="ArgumentException">A dimension or point of the value is out of range.</exception>
    public unsafe ColliderShape2D Shape
    {
        get
        {
            FfiColliderShape2D shape;
            int pointCount;
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_collider2d_get_shape(Entity, (nint)(&shape), (nint)(&pointCount)),
                "Failed to read Collider2D.Shape",
                ColliderException.From
            );
            var points = new Vector2[pointCount];
            fixed (Vector2* pointsPtr = points)
            {
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_collider2d_get_shape_points(Entity, (nint)pointsPtr, points.Length),
                    "Failed to read Collider2D.Shape",
                    ColliderException.From
                );
            }
            return ColliderShape2D.FromNative(shape, points);
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            var native = value.ToNative(nameof(value));
            FfiColliderShape2D shape = native.Shape;
            fixed (Vector2* pointsPtr = native.Points)
            {
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_collider2d_set_shape(
                        Entity,
                        (nint)(&shape),
                        (nint)pointsPtr,
                        native.Points.Length
                    ),
                    "Failed to write Collider2D.Shape",
                    ColliderException.From
                );
            }
        }
    }

    /// <summary>Whether this collider is a trigger that reports overlaps without blocking bodies.</summary>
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

    [Range(0f, 1f)]
    public float Friction
    {
        get => RuntimeReferenceGuards.RequireUnitInterval(ReadProps().Friction, nameof(Friction));
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            FfiColliderProps2D data = ReadProps();
            data.Friction = value;
            WriteProps(data);
        }
    }

    [Range(0f, 1f)]
    public float Restitution
    {
        get => RuntimeReferenceGuards.RequireUnitInterval(ReadProps().Restitution, nameof(Restitution));
        set
        {
            value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value));
            FfiColliderProps2D data = ReadProps();
            data.Restitution = value;
            WriteProps(data);
        }
    }

    public CombineMode FrictionCombine
    {
        get => PhysicsGuards.RequireCombineMode((CombineMode)ReadProps().FrictionCombine, nameof(FrictionCombine));
        set
        {
            value = PhysicsGuards.RequireCombineMode(value, nameof(value));
            FfiColliderProps2D data = ReadProps();
            data.FrictionCombine = (byte)value;
            WriteProps(data);
        }
    }

    public CombineMode RestitutionCombine
    {
        get =>
            PhysicsGuards.RequireCombineMode((CombineMode)ReadProps().RestitutionCombine, nameof(RestitutionCombine));
        set
        {
            value = PhysicsGuards.RequireCombineMode(value, nameof(value));
            FfiColliderProps2D data = ReadProps();
            data.RestitutionCombine = (byte)value;
            WriteProps(data);
        }
    }

    public CollisionFilter Filter
    {
        get
        {
            FfiColliderProps2D data = ReadProps();
            return new(data.CollisionMembership, data.CollisionMask);
        }
        set
        {
            FfiColliderProps2D data = ReadProps();
            data.CollisionMembership = value.Membership.Value;
            data.CollisionMask = value.Mask.Value;
            WriteProps(data);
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

    private FfiColliderProps2D ReadProps() =>
        PhysicsGuards.ReadNativeStruct<FfiColliderProps2D>(
            Entity,
            NativeMethods.acacia_collider2d_get_props,
            "Failed to read Collider2D properties",
            ColliderException.From
        );

    private void WriteProps(FfiColliderProps2D data) =>
        PhysicsGuards.WriteNativeStruct(
            Entity,
            in data,
            NativeMethods.acacia_collider2d_set_props,
            "Failed to write Collider2D properties",
            ColliderException.From
        );
}
