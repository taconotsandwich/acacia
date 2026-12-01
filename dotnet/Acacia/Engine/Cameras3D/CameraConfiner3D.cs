using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Cameras3D;

[Icon(EditorIcons.Camera)]
public sealed partial class CameraConfiner3D : AcaciaScript3D, ILateUpdate
{
    public Vector3 BoundsCenter;
    public Vector3 BoundsSize = new(100.0f, 100.0f, 100.0f);

    public void LateUpdate()
    {
        Transform3D.WorldPosition = Clamp(
            Transform3D.WorldPosition,
            Aabb3D.FromCenterSize(BoundsCenter, BoundsSize));
    }

    internal static Vector3 Clamp(Vector3 position, Aabb3D bounds)
    {
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        Vector3 min = bounds.Min;
        Vector3 max = bounds.Max;
        RuntimeReferenceGuards.RequireFinite(min, $"{nameof(bounds)}.{nameof(bounds.Min)}");
        RuntimeReferenceGuards.RequireFinite(max, $"{nameof(bounds)}.{nameof(bounds.Max)}");
        if (min.X > max.X || min.Y > max.Y || min.Z > max.Z)
            throw new ArgumentOutOfRangeException(nameof(bounds), bounds, "Bounds size must be non-negative.");

        return new Vector3(
            Math.Clamp(position.X, min.X, max.X),
            Math.Clamp(position.Y, min.Y, max.Y),
            Math.Clamp(position.Z, min.Z, max.Z));
    }
}
