namespace Acacia.Engine.Rendering3D;

/// <summary>
/// The lens effects a <see cref="Camera3D"/> draws. Each is drawn only when
/// the camera names it and its renderer carries the matching feature.
/// </summary>
[Flags]
public enum CameraEffects : byte
{
    None = 0,

    /// <summary>Blur what lies off the plane the camera's <see cref="CameraLens"/> focuses on.</summary>
    DepthOfField = 1,

    /// <summary>Blur along camera and object motion.</summary>
    MotionBlur = 2,
}
