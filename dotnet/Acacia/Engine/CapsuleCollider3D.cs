namespace Acacia.Engine;

public sealed partial class CapsuleCollider3D : Collider3D
{
    internal CapsuleCollider3D(EntityRef entity) : base(entity) { }

    public float HalfHeight
    {
        get { unsafe { FfiCapsuleCollider data; NativeMethods.acacia_capsule_collider_get(Entity.Inner, (nint)(&data)); return data.HalfHeight; } }
        set { value = PhysicsGuards.RequireNonNegative(value, nameof(value)); unsafe { FfiCapsuleCollider data; NativeMethods.acacia_capsule_collider_get(Entity.Inner, (nint)(&data)); data.HalfHeight = value; NativeMethods.acacia_capsule_collider_set(Entity.Inner, (nint)(&data)); } }
    }

    public float Radius
    {
        get { unsafe { FfiCapsuleCollider data; NativeMethods.acacia_capsule_collider_get(Entity.Inner, (nint)(&data)); return data.Radius; } }
        set { value = PhysicsGuards.RequirePositive(value, nameof(value)); unsafe { FfiCapsuleCollider data; NativeMethods.acacia_capsule_collider_get(Entity.Inner, (nint)(&data)); data.Radius = value; NativeMethods.acacia_capsule_collider_set(Entity.Inner, (nint)(&data)); } }
    }
}
