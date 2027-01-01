namespace Acacia.Engine.Physics;

/// <summary>
/// Which layers a collider is on (<see cref="Membership"/>) and which it meets (<see cref="Mask"/>). Two
/// colliders meet when each is on a layer the other's mask holds. An unset filter is <see cref="Default"/>.
/// </summary>
[Serializable]
public record struct CollisionFilter : ISerializationCallbacks
{
    [SerializeField]
    private uint? _membership;

    [SerializeField]
    private uint? _mask;

    public CollisionFilter(PhysicsLayerMask membership, PhysicsLayerMask mask)
    {
        _membership = membership.Value;
        _mask = mask.Value;
    }

    /// <summary>The layers the collider is on.</summary>
    public PhysicsLayerMask Membership
    {
        readonly get => _membership ?? PhysicsLayerMask.Default;
        init => _membership = value.Value;
    }

    /// <summary>The layers the collider meets.</summary>
    public PhysicsLayerMask Mask
    {
        readonly get => _mask ?? PhysicsLayerMask.All;
        init => _mask = value.Value;
    }

    /// <summary>On the default layer, meeting every layer.</summary>
    public static CollisionFilter Default => new(PhysicsLayerMask.Default, PhysicsLayerMask.All);

    public readonly bool Allows(CollisionFilter other) =>
        (Membership.Value & other.Mask.Value) != 0 && (other.Membership.Value & Mask.Value) != 0;

    public readonly bool Equals(CollisionFilter other) => Membership == other.Membership && Mask == other.Mask;

    public override readonly int GetHashCode() => HashCode.Combine(Membership, Mask);

    void ISerializationCallbacks.OnBeforeSave()
    {
        _membership = Membership.Value;
        _mask = Mask.Value;
    }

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
