namespace Acacia.Engine;

public sealed partial class SphereCollider3D : Collider3D
{
    internal SphereCollider3D(EntityRef entity) : base(entity) { }

    public float Radius
    {
        get { unsafe { FfiSphereCollider data; NativeMethods.acacia_sphere_collider_get(Entity.Inner, (nint)(&data)); return data.Radius; } }
        set { value = PhysicsGuards.RequirePositive(value, nameof(value)); unsafe { FfiSphereCollider data; NativeMethods.acacia_sphere_collider_get(Entity.Inner, (nint)(&data)); data.Radius = value; NativeMethods.acacia_sphere_collider_set(Entity.Inner, (nint)(&data)); } }
    }
}
