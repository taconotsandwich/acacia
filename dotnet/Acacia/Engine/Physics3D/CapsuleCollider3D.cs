namespace Acacia.Engine.Physics3D;

public sealed partial class CapsuleCollider3D : Collider3D
{
    internal CapsuleCollider3D(EntityRef entity)
        : base(entity) { }

    public float HalfHeight
    {
        get => PhysicsGuards.RequireNonNegative(ReadCapsule().HalfHeight, nameof(HalfHeight));
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            FfiCapsuleCollider data = ReadCapsule();
            data.HalfHeight = value;
            WriteCapsule(data);
        }
    }

    public float Radius
    {
        get => PhysicsGuards.RequirePositive(ReadCapsule().Radius, nameof(Radius));
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            FfiCapsuleCollider data = ReadCapsule();
            data.Radius = value;
            WriteCapsule(data);
        }
    }

    private unsafe FfiCapsuleCollider ReadCapsule()
    {
        FfiCapsuleCollider data;
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_capsule_collider3d_get(Entity.Inner, (nint)(&data)),
            "Failed to read CapsuleCollider3D"
        );
        return data;
    }

    private unsafe void WriteCapsule(FfiCapsuleCollider data)
    {
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_capsule_collider3d_set(Entity.Inner, (nint)(&data)),
            "Failed to write CapsuleCollider3D"
        );
    }
}
