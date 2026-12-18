#nullable enable

namespace Acacia.Engine.Physics2D;

/// <summary>Vertical (local-Y axis) capsule collider component for 2D physics.</summary>
public sealed partial class CapsuleCollider2D : Collider2D
{
    internal CapsuleCollider2D(EntityRef entity)
        : base(entity) { }

    /// <summary>Half the length of the capsule's straight section along the local-Y axis.</summary>
    [Range(0f, 1000f)]
    public float HalfHeight
    {
        get
        {
            unsafe
            {
                FfiCapsuleCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider2d_get(Entity.Inner, (nint)(&data)),
                    "Failed to read CapsuleCollider2D"
                );
                return PhysicsGuards.RequireNonNegative(data.HalfHeight, nameof(HalfHeight));
            }
        }
        set
        {
            value = PhysicsGuards.RequireNonNegative(value, nameof(value));
            unsafe
            {
                FfiCapsuleCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider2d_get(Entity.Inner, (nint)(&data)),
                    "Failed to read CapsuleCollider2D"
                );
                data.HalfHeight = value;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider2d_set(Entity.Inner, (nint)(&data)),
                    "Failed to write CapsuleCollider2D"
                );
            }
        }
    }

    /// <summary>Radius of the capsule's hemispherical caps.</summary>
    [Range(0f, 1000f)]
    public float Radius
    {
        get
        {
            unsafe
            {
                FfiCapsuleCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider2d_get(Entity.Inner, (nint)(&data)),
                    "Failed to read CapsuleCollider2D"
                );
                return PhysicsGuards.RequirePositive(data.Radius, nameof(Radius));
            }
        }
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                FfiCapsuleCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider2d_get(Entity.Inner, (nint)(&data)),
                    "Failed to read CapsuleCollider2D"
                );
                data.Radius = value;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_capsule_collider2d_set(Entity.Inner, (nint)(&data)),
                    "Failed to write CapsuleCollider2D"
                );
            }
        }
    }
}
