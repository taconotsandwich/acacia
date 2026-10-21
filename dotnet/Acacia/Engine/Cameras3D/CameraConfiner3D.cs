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
            new Bounds3D(BoundsCenter, BoundsSize));
    }

    internal static Vector3 Clamp(Vector3 position, Bounds3D bounds)
    {
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        RuntimeReferenceGuards.RequireFinite(bounds.Center, $"{nameof(bounds)}.{nameof(bounds.Center)}");
        RuntimeReferenceGuards.RequireFinite(bounds.Extents, $"{nameof(bounds)}.{nameof(bounds.Extents)}");
        if (bounds.Extents.X < 0.0f || bounds.Extents.Y < 0.0f || bounds.Extents.Z < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(bounds), bounds, "Bounds extents must be non-negative.");

        var min = bounds.Min;
        var max = bounds.Max;
        return new Vector3(
            Math.Clamp(position.X, min.X, max.X),
            Math.Clamp(position.Y, min.Y, max.Y),
            Math.Clamp(position.Z, min.Z, max.Z));
    }
}
