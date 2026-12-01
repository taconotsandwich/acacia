using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Cameras2D;

[Icon(EditorIcons.Camera)]
public sealed partial class CameraConfiner2D : AcaciaScript2D, ILateUpdate
{
    public Vector2 BoundsCenter;
    public Vector2 BoundsSize = new(100.0f, 100.0f);

    public void LateUpdate()
    {
        Transform2D.WorldPosition = Clamp(
            Transform2D.WorldPosition,
            Aabb2D.FromCenterSize(BoundsCenter, BoundsSize));
    }

    internal static Vector2 Clamp(Vector2 position, Aabb2D bounds)
    {
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        Vector2 min = bounds.Min;
        Vector2 max = bounds.Max;
        RuntimeReferenceGuards.RequireFinite(min, $"{nameof(bounds)}.{nameof(bounds.Min)}");
        RuntimeReferenceGuards.RequireFinite(max, $"{nameof(bounds)}.{nameof(bounds.Max)}");
        if (min.X > max.X || min.Y > max.Y)
            throw new ArgumentOutOfRangeException(nameof(bounds), bounds, "Bounds size must be non-negative.");

        return new Vector2(
            Math.Clamp(position.X, min.X, max.X),
            Math.Clamp(position.Y, min.Y, max.Y));
    }
}
