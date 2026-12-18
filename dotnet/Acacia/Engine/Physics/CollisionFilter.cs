namespace Acacia.Engine.Physics;

public readonly record struct CollisionFilter(PhysicsLayerMask Membership, PhysicsLayerMask Mask)
{
    public static CollisionFilter Default => new(PhysicsLayerMask.Default, PhysicsLayerMask.All);

    public bool Allows(CollisionFilter other) =>
        (Membership.Value & other.Mask.Value) != 0 && (other.Membership.Value & Mask.Value) != 0;

    public static unsafe CollisionFilter FromPreset(string name)
    {
        RuntimeReferenceGuards.RequireName(name, nameof(name));
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        uint membership,
            mask;
        fixed (byte* ptr = bytes)
        {
            var status = NativeMethods.acacia_collision_preset_get(
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&membership),
                (IntPtr)(&mask)
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Cannot resolve collision preset", status));
        }
        return new(membership, mask);
    }
}
