using Acacia.Engine.Cameras;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Tweening;

public static partial class TweenTargets
{
    /// <summary>Vertical perspective field of view, in radians.</summary>
    public static TweenTarget<float> CameraFieldOfView(CameraRef camera) =>
        CameraTarget(camera, "camera_field_of_view");

    /// <summary>Full visible vertical height, in world units.</summary>
    public static TweenTarget<float> CameraOrthographicSize(CameraRef camera) =>
        CameraTarget(camera, "camera_orthographic_size");

    private static TweenTarget<float> CameraTarget(CameraRef camera, string kind)
    {
        RequireEntityIdentity(camera.Entity);
        return new(new(default, Adapter: new(kind, Entity: camera.Entity.Inner.Bits)));
    }
}
