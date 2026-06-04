namespace Acacia.Engine;

public sealed partial class ConeCollider3D : Collider3D
{
    internal ConeCollider3D(EntityRef entity) : base(entity) { }

    public float HalfHeight
    {
        get { unsafe { FfiConeCollider data; NativeMethods.acacia_cone_collider_get(Entity.Inner, (nint)(&data)); return data.HalfHeight; } }
        set { value = PhysicsGuards.RequirePositive(value, nameof(value)); unsafe { FfiConeCollider data; NativeMethods.acacia_cone_collider_get(Entity.Inner, (nint)(&data)); data.HalfHeight = value; NativeMethods.acacia_cone_collider_set(Entity.Inner, (nint)(&data)); } }
    }

    public float Radius
    {
        get { unsafe { FfiConeCollider data; NativeMethods.acacia_cone_collider_get(Entity.Inner, (nint)(&data)); return data.Radius; } }
        set { value = PhysicsGuards.RequirePositive(value, nameof(value)); unsafe { FfiConeCollider data; NativeMethods.acacia_cone_collider_get(Entity.Inner, (nint)(&data)); data.Radius = value; NativeMethods.acacia_cone_collider_set(Entity.Inner, (nint)(&data)); } }
    }
}
