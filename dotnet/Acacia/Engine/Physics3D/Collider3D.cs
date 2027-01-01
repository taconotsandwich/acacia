using System.Numerics;
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics3D;

/// <summary>The collision shape and surface properties of a 3D entity.</summary>
public sealed partial class Collider3D : Component3D
{
    internal Collider3D(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    /// <summary>The geometry of this collider in its local space.</summary>
    /// <exception cref="ArgumentNullException">The value is null.</exception>
    /// <exception cref="ArgumentException">
    /// A dimension, point, index or height of the value is out of range.
    /// </exception>
    public unsafe ColliderShape3D Shape
    {
        get
        {
            FfiColliderShape3D shape;
            int pointCount;
            int indexCount;
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_collider3d_get_shape(
                    Entity,
                    (nint)(&shape),
                    (nint)(&pointCount),
                    (nint)(&indexCount)
                ),
                "Failed to read Collider3D.Shape",
                ColliderException.From
            );
            var points = new Vector3[pointCount];
            var indices = new uint[indexCount];
            var heights = new float[ColliderShape3D.HeightCount(shape)];
            fixed (Vector3* pointsPtr = points)
            fixed (uint* indicesPtr = indices)
            fixed (float* heightsPtr = heights)
            {
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_collider3d_get_shape_data(
                        Entity,
                        (nint)pointsPtr,
                        points.Length,
                        (nint)indicesPtr,
                        indices.Length,
                        (nint)heightsPtr,
                        heights.Length
                    ),
                    "Failed to read Collider3D.Shape",
                    ColliderException.From
                );
            }
            return ColliderShape3D.FromNative(shape, points, indices, heights);
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            var native = value.ToNative(nameof(value));
            FfiColliderShape3D shape = native.Shape;
            fixed (Vector3* pointsPtr = native.Points)
            fixed (uint* indicesPtr = native.Indices)
            fixed (float* heightsPtr = native.Heights)
            {
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_collider3d_set_shape(
                        Entity,
                        (nint)(&shape),
                        (nint)pointsPtr,
                        native.Points.Length,
                        (nint)indicesPtr,
                        native.Indices.Length,
                        (nint)heightsPtr,
                        native.Heights.Length
                    ),
                    "Failed to write Collider3D.Shape",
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
            FfiColliderProps3D data = ReadProps();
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
            FfiColliderProps3D data = ReadProps();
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
            FfiColliderProps3D data = ReadProps();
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
            FfiColliderProps3D data = ReadProps();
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
            FfiColliderProps3D data = ReadProps();
            data.RestitutionCombine = (byte)value;
            WriteProps(data);
        }
    }

    public CollisionFilter Filter
    {
        get
        {
            FfiColliderProps3D data = ReadProps();
            return new(data.CollisionMembership, data.CollisionMask);
        }
        set
        {
            FfiColliderProps3D data = ReadProps();
            data.CollisionMembership = value.Membership.Value;
            data.CollisionMask = value.Mask.Value;
            WriteProps(data);
        }
    }

    /// <summary>The offset of the shape from the entity origin, in the entity's local space.</summary>
    public Vector3 Offset
    {
        get
        {
            FfiColliderProps3D data = ReadProps();
            var value = new Vector3(data.Offset.X, data.Offset.Y, data.Offset.Z);
            PhysicsGuards.RequireFinite(value, nameof(Offset));
            return value;
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            FfiColliderProps3D data = ReadProps();
            data.Offset = new Vec3
            {
                X = value.X,
                Y = value.Y,
                Z = value.Z,
            };
            WriteProps(data);
        }
    }

    [Range(0.01f, 100f)]
    public float Density
    {
        get => PhysicsGuards.RequirePositive(ReadProps().Density, nameof(Density));
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            FfiColliderProps3D data = ReadProps();
            data.Density = value;
            WriteProps(data);
        }
    }

    [Range(0f, 0.1f)]
    public float ContactSkin
    {
        get => PhysicsGuards.RequireNonNegative(ReadProps().ContactSkin, nameof(ContactSkin));
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiColliderProps3D data = ReadProps();
            data.ContactSkin = value;
            WriteProps(data);
        }
    }

    private FfiColliderProps3D ReadProps() =>
        PhysicsGuards.ReadNativeStruct<FfiColliderProps3D>(
            Entity,
            NativeMethods.acacia_collider3d_get_props,
            "Failed to read Collider3D properties",
            ColliderException.From
        );

    private void WriteProps(FfiColliderProps3D data) =>
        PhysicsGuards.WriteNativeStruct(
            Entity,
            in data,
            NativeMethods.acacia_collider3d_set_props,
            "Failed to write Collider3D properties",
            ColliderException.From
        );
}
