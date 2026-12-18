#nullable enable

namespace Acacia.Engine.Physics2D;

/// <summary>Circle collider component for 2D physics.</summary>
public sealed partial class CircleCollider : Collider2D
{
    internal CircleCollider(EntityRef entity)
        : base(entity) { }

    /// <summary>Radius of the circle in world units.</summary>
    [Range(0f, 1000f)]
    public float Radius
    {
        get
        {
            unsafe
            {
                FfiCircleCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_circle_collider_get(Entity.Inner, (nint)(&data)),
                    "Failed to read CircleCollider"
                );
                return PhysicsGuards.RequirePositive(data.Radius, nameof(Radius));
            }
        }
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                var data = new FfiCircleCollider2D { Radius = value };
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_circle_collider_set(Entity.Inner, (nint)(&data)),
                    "Failed to write CircleCollider"
                );
            }
        }
    }
}
