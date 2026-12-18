namespace Acacia.Engine.Physics3D;

public sealed partial class BoxCollider3D : Collider3D
{
    internal BoxCollider3D(EntityRef entity)
        : base(entity) { }

    public System.Numerics.Vector3 HalfExtents
    {
        get
        {
            FfiBoxCollider data = ReadBox();
            var value = new System.Numerics.Vector3(data.HalfExtents.X, data.HalfExtents.Y, data.HalfExtents.Z);
            return PhysicsGuards.RequirePositive(value, nameof(HalfExtents));
        }
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            FfiBoxCollider data = ReadBox();
            data.HalfExtents = new Vec3
            {
                X = value.X,
                Y = value.Y,
                Z = value.Z,
            };
            WriteBox(data);
        }
    }

    private unsafe FfiBoxCollider ReadBox()
    {
        FfiBoxCollider data;
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_box_collider3d_get(Entity.Inner, (nint)(&data)),
            "Failed to read BoxCollider3D"
        );
        return data;
    }

    private unsafe void WriteBox(FfiBoxCollider data)
    {
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_box_collider3d_set(Entity.Inner, (nint)(&data)),
            "Failed to write BoxCollider3D"
        );
    }
}
