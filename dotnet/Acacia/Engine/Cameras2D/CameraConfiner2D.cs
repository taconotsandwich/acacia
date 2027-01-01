using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Cameras2D;

/// <summary>
/// Keeps this entity inside a box. It runs in LateUpdate at execution order 1100: after <see cref="CameraFollow2D"/>
/// at 1000 and before <see cref="CameraBrain2D"/> at 1200.
/// </summary>
[Icon(EditorIcons.Camera)]
[ExecutionOrder(CameraExecutionOrder.Confiner)]
public sealed partial class CameraConfiner2D : AcaciaScript2D, ILateUpdate
{
    /// <summary>The middle of the box, in world space.</summary>
    public Vector2 BoundsCenter;

    /// <summary>The full size of the box. Not negative.</summary>
    public Vector2 BoundsSize = new(100.0f, 100.0f);

    void ILateUpdate.LateUpdate()
    {
        Transform2D.WorldPosition = Clamp(Transform2D.WorldPosition, Rect.FromCenterSize(BoundsCenter, BoundsSize));
    }

    internal static Vector2 Clamp(Vector2 position, Rect bounds)
    {
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        Vector2 min = bounds.Min;
        Vector2 max = bounds.Max;
        RuntimeReferenceGuards.RequireFinite(min, $"{nameof(bounds)}.{nameof(bounds.Min)}");
        RuntimeReferenceGuards.RequireFinite(max, $"{nameof(bounds)}.{nameof(bounds.Max)}");
        if (min.X > max.X || min.Y > max.Y)
            throw new ArgumentOutOfRangeException(nameof(bounds), bounds, "Bounds size must be non-negative.");

        return new Vector2(Math.Clamp(position.X, min.X, max.X), Math.Clamp(position.Y, min.Y, max.Y));
    }
}
