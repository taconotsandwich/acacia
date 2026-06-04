namespace Acacia.Engine;

public sealed partial class CylinderCollider3D : Collider3D
{
    internal CylinderCollider3D(EntityRef entity) : base(entity) { }

    public float HalfHeight
    {
        get { unsafe { FfiCylinderCollider data; NativeMethods.acacia_cylinder_collider_get(Entity.Inner, (nint)(&data)); return data.HalfHeight; } }
        set { value = PhysicsGuards.RequirePositive(value, nameof(value)); unsafe { FfiCylinderCollider data; NativeMethods.acacia_cylinder_collider_get(Entity.Inner, (nint)(&data)); data.HalfHeight = value; NativeMethods.acacia_cylinder_collider_set(Entity.Inner, (nint)(&data)); } }
    }

    public float Radius
    {
        get { unsafe { FfiCylinderCollider data; NativeMethods.acacia_cylinder_collider_get(Entity.Inner, (nint)(&data)); return data.Radius; } }
        set { value = PhysicsGuards.RequirePositive(value, nameof(value)); unsafe { FfiCylinderCollider data; NativeMethods.acacia_cylinder_collider_get(Entity.Inner, (nint)(&data)); data.Radius = value; NativeMethods.acacia_cylinder_collider_set(Entity.Inner, (nint)(&data)); } }
    }
}
