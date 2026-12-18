#nullable enable
using System.Numerics;

namespace Acacia.Engine.Physics2D;

/// <summary>Axis-aligned box collider component for 2D physics.</summary>
public sealed partial class BoxCollider2D : Collider2D
{
    internal BoxCollider2D(EntityRef entity)
        : base(entity) { }

    /// <summary>Half-extents of the box (half width, half height) in world units.</summary>
    public Vector2 HalfExtents
    {
        get
        {
            unsafe
            {
                FfiBoxCollider2D data;
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_box_collider2d_get(Entity.Inner, (nint)(&data)),
                    "Failed to read BoxCollider2D"
                );
                var value = new Vector2(data.HalfExtents.X, data.HalfExtents.Y);
                return PhysicsGuards.RequirePositive(value, nameof(HalfExtents));
            }
        }
        set
        {
            value = PhysicsGuards.RequirePositive(value, nameof(value));
            unsafe
            {
                var data = new FfiBoxCollider2D
                {
                    HalfExtents = new Vec2 { X = value.X, Y = value.Y },
                };
                PhysicsGuards.ThrowIfFailed(
                    NativeMethods.acacia_box_collider2d_set(Entity.Inner, (nint)(&data)),
                    "Failed to write BoxCollider2D"
                );
            }
        }
    }

    /// <summary>Full size of the box (twice the half-extents).</summary>
    public Vector2 Size
    {
        get => HalfExtents * 2f;
        set => HalfExtents = PhysicsGuards.RequirePositive(value, nameof(value)) * 0.5f;
    }
}
