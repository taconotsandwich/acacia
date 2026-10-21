using System.Numerics;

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
            new ConfinerBounds2D(BoundsCenter, BoundsSize));
    }

    internal static Vector2 Clamp(Vector2 position, ConfinerBounds2D bounds)
    {
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        var min = bounds.Min;
        var max = bounds.Max;
        return new Vector2(
            Math.Clamp(position.X, min.X, max.X),
            Math.Clamp(position.Y, min.Y, max.Y));
    }

    internal readonly record struct ConfinerBounds2D
    {
        public ConfinerBounds2D(Vector2 center, Vector2 size)
        {
            RuntimeReferenceGuards.RequireFinite(center, nameof(center));
            RuntimeReferenceGuards.RequireFinite(size, nameof(size));
            if (size.X < 0.0f || size.Y < 0.0f)
                throw new ArgumentOutOfRangeException(nameof(size), size, "Bounds size components must be non-negative.");
            Center = center;
            Extents = size * 0.5f;
        }

        public Vector2 Center { get; }

        public Vector2 Extents { get; }

        public Vector2 Min => Center - Extents;

        public Vector2 Max => Center + Extents;
    }
}
