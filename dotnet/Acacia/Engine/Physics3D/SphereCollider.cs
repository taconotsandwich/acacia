namespace Acacia.Engine.Physics3D;

public sealed partial class SphereCollider : Collider3D
{
    internal SphereCollider(EntityRef entity)
        : base(entity) { }

    public float Radius
    {
        get => PhysicsGuards.RequirePositive(ReadSphere().Radius, nameof(Radius));
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            FfiSphereCollider data = ReadSphere();
            data.Radius = value;
            WriteSphere(data);
        }
    }

    private unsafe FfiSphereCollider ReadSphere()
    {
        FfiSphereCollider data;
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_sphere_collider_get(Entity.Inner, (nint)(&data)),
            "Failed to read SphereCollider"
        );
        return data;
    }

    private unsafe void WriteSphere(FfiSphereCollider data)
    {
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_sphere_collider_set(Entity.Inner, (nint)(&data)),
            "Failed to write SphereCollider"
        );
    }
}
