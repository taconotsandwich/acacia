namespace Acacia.Engine.Physics3D;

public sealed partial class ConeCollider : Collider3D
{
    internal ConeCollider(Entity entity)
        : base(entity) { }

    public float HalfHeight
    {
        get => PhysicsGuards.RequirePositive(ReadCone().HalfHeight, nameof(HalfHeight));
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            FfiConeCollider data = ReadCone();
            data.HalfHeight = value;
            WriteCone(data);
        }
    }

    public float Radius
    {
        get => PhysicsGuards.RequirePositive(ReadCone().Radius, nameof(Radius));
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            FfiConeCollider data = ReadCone();
            data.Radius = value;
            WriteCone(data);
        }
    }

    private unsafe FfiConeCollider ReadCone()
    {
        FfiConeCollider data;
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_cone_collider_get(Entity, (nint)(&data)),
            "Failed to read ConeCollider"
        );
        return data;
    }

    private unsafe void WriteCone(FfiConeCollider data)
    {
        PhysicsGuards.ThrowIfFailed(
            NativeMethods.acacia_cone_collider_set(Entity, (nint)(&data)),
            "Failed to write ConeCollider"
        );
    }
}
