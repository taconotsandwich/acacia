namespace Acacia.Engine;

public sealed partial class SphereCollider3D : Collider3D
{
    internal SphereCollider3D(EntityRef entity) : base(entity) { }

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
            "Failed to read SphereCollider3D");
        return data;
    }

    private unsafe void WriteSphere(FfiSphereCollider data)
    {
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_sphere_collider_set(Entity.Inner, (nint)(&data)),
            "Failed to write SphereCollider3D");
    }
}
