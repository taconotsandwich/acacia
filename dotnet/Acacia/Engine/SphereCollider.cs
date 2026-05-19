namespace Acacia.Engine;

public sealed partial class SphereCollider : Collider
{
    internal SphereCollider(EntityRef entity) : base(entity) { }

    public float Radius
    {
        get { unsafe { FfiSphereCollider data; NativeMethods.acacia_sphere_collider_get(Entity.Inner, (nint)(&data)); return data.Radius; } }
        set { unsafe { FfiSphereCollider data; NativeMethods.acacia_sphere_collider_get(Entity.Inner, (nint)(&data)); data.Radius = value; NativeMethods.acacia_sphere_collider_set(Entity.Inner, (nint)(&data)); } }
    }
}
