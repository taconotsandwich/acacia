namespace Acacia.Engine.Physics3D;

public sealed partial class CylinderCollider : Collider3D
{
    internal CylinderCollider(EntityRef entity)
        : base(entity) { }

    public float HalfHeight
    {
        get => PhysicsGuards.RequirePositive(ReadCylinder().HalfHeight, nameof(HalfHeight));
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            FfiCylinderCollider data = ReadCylinder();
            data.HalfHeight = value;
            WriteCylinder(data);
        }
    }

    public float Radius
    {
        get => PhysicsGuards.RequirePositive(ReadCylinder().Radius, nameof(Radius));
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            FfiCylinderCollider data = ReadCylinder();
            data.Radius = value;
            WriteCylinder(data);
        }
    }

    private unsafe FfiCylinderCollider ReadCylinder()
    {
        FfiCylinderCollider data;
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_cylinder_collider_get(Entity.Inner, (nint)(&data)),
            "Failed to read CylinderCollider"
        );
        return data;
    }

    private unsafe void WriteCylinder(FfiCylinderCollider data)
    {
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_cylinder_collider_set(Entity.Inner, (nint)(&data)),
            "Failed to write CylinderCollider"
        );
    }
}
