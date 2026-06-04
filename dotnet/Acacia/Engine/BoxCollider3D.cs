namespace Acacia.Engine;

public sealed partial class BoxCollider3D : Collider3D
{
    internal BoxCollider3D(EntityRef entity) : base(entity) { }

    public System.Numerics.Vector3 HalfExtents
    {
        get { unsafe { FfiBoxCollider data; NativeMethods.acacia_box_collider_get(Entity.Inner, (nint)(&data)); return new System.Numerics.Vector3(data.HalfExtents.X, data.HalfExtents.Y, data.HalfExtents.Z); } }
        set { value = PhysicsGuards.RequirePositive(value, nameof(value)); unsafe { FfiBoxCollider data; NativeMethods.acacia_box_collider_get(Entity.Inner, (nint)(&data)); data.HalfExtents = new Vec3 { X = value.X, Y = value.Y, Z = value.Z }; NativeMethods.acacia_box_collider_set(Entity.Inner, (nint)(&data)); } }
    }
}
