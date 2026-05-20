using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// 2D variant of <see cref="Transform"/> position access. The base
/// <see cref="Transform.LocalPosition"/> reads the 3D <c>Transform</c>
/// component; entities that only carry <c>LocalTransform2D</c> (as scaffolded
/// by `acacia new --2d`) need this 2D-aware path.
/// </summary>
public sealed partial class Transform
{
    /// <summary>
    /// Get or set this node's local-space 2D position. Wraps
    /// <c>acacia_entity_(get|set)_position_2d</c>.
    /// </summary>
    public Vector2 LocalPosition2D
    {
        get
        {
            unsafe
            {
                Vec2 v;
                NativeMethods.acacia_entity_get_position_2d(_entity, (IntPtr)(&v));
                return new Vector2(v.X, v.Y);
            }
        }
        set
        {
            unsafe
            {
                var v = new Vec2 { X = value.X, Y = value.Y };
                NativeMethods.acacia_entity_set_position_2d(_entity, (IntPtr)(&v));
            }
        }
    }

    /// <summary>
    /// Read this node's world-space 2D position via
    /// <c>acacia_entity_get_global_position_2d</c>.
    /// </summary>
    public Vector2 WorldPosition2D
    {
        get
        {
            unsafe
            {
                Vec2 v;
                NativeMethods.acacia_entity_get_global_position_2d(_entity, (IntPtr)(&v));
                return new Vector2(v.X, v.Y);
            }
        }
    }
}
