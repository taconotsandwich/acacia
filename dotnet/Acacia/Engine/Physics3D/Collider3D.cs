using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics3D;

public abstract partial class Collider3D : Component3D
{
    internal Collider3D(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>The shape type of this collider (Box, Sphere, Capsule, etc.).</summary>
    public ColliderShapeType3D ShapeType
    {
        get
        {
            unsafe
            {
                byte t;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_collider3d_get_type(Entity.Inner, (nint)(&t)),
                    "Failed to read Collider3D.ShapeType"
                );
                var shape = (ColliderShapeType3D)t;
                EnumGuards.ThrowIfUndefined(shape, nameof(ShapeType));
                return shape;
            }
        }
    }

    public System.Numerics.Vector3 Offset
    {
        get
        {
            ColliderProps data = ReadProps();
            var value = new System.Numerics.Vector3(data.Offset.X, data.Offset.Y, data.Offset.Z);
            PhysicsGuards.RequireFinite(value, nameof(Offset));
            return value;
        }
        set
        {
            value = PhysicsGuards.RequireFinite(value, nameof(value));
            ColliderProps data = ReadProps();
            data.Offset = new Vec3
            {
                X = value.X,
                Y = value.Y,
                Z = value.Z,
            };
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
            ColliderProps data = ReadProps();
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
            ColliderProps data = ReadProps();
            data.Restitution = value;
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
            ColliderProps data = ReadProps();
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
            ColliderProps data = ReadProps();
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
            ColliderProps data = ReadProps();
            data.IsTrigger = value ? (byte)1 : (byte)0;
            WriteProps(data);
        }
    }

    public CombineMode FrictionCombine
    {
        get => PhysicsGuards.RequireCombineMode((CombineMode)ReadProps().FrictionCombine, nameof(FrictionCombine));
        set
        {
            value = PhysicsGuards.RequireCombineMode(value, nameof(value));
            ColliderProps data = ReadProps();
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
            ColliderProps data = ReadProps();
            data.RestitutionCombine = (byte)value;
            WriteProps(data);
        }
    }

    private unsafe ColliderProps ReadProps()
    {
        ColliderProps data;
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_collider_props3d_get(Entity.Inner, (nint)(&data)),
            "Failed to read Collider3D properties"
        );
        return data;
    }

    private unsafe void WriteProps(ColliderProps data)
    {
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_collider_props3d_set(Entity.Inner, (nint)(&data)),
            "Failed to write Collider3D properties"
        );
    }
}
