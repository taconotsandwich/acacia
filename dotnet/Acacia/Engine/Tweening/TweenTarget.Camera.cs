namespace Acacia.Engine.Tweening;

public static partial class TweenTarget
{
    /// <summary>Vertical perspective field of view of the camera on <paramref name="camera"/>, in radians.</summary>
    public static TweenTarget<float> CameraFieldOfView(Entity camera) => CameraTarget(camera, "camera_field_of_view");

    /// <summary>Full visible vertical height of the camera on <paramref name="camera"/>, in world units.</summary>
    public static TweenTarget<float> CameraOrthographicSize(Entity camera) =>
        CameraTarget(camera, "camera_orthographic_size");

    private static TweenTarget<float> CameraTarget(Entity camera, string kind)
    {
        RequireEntityIdentity(camera);
        return new(new(default, Adapter: new(kind, Entity: camera.Bits)));
    }
}
