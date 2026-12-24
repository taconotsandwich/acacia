using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Cameras3D;

/// <summary>
/// The fundamental data unit flowing through the Cinemachine pipeline. Every
/// pipeline stage (Body, Aim, Noise, Extensions) reads and writes a
/// <see cref="CameraState3D"/>, and the Brain blends between two of them.
/// </summary>
public struct CameraState3D
{
    /// <summary>World-space camera position.</summary>
    public Vector3 Position;

    /// <summary>World-space camera orientation.</summary>
    public Quaternion Rotation;

    /// <summary>Roll angle ("Dutch tilt"), in degrees.</summary>
    public float Dutch;

    /// <summary>The lens: field of view, clip planes, sensor, aperture, focus and aperture blades.</summary>
    public CameraLens Lens;

    /// <summary>
    /// A sensible identity state: zero position, identity rotation and the default lens,
    /// a 60 degree vertical field of view between conventional clip planes.
    /// </summary>
    public static CameraState3D Default =>
        new CameraState3D
        {
            Position = Vector3.Zero,
            Rotation = Quaternion.Identity,
            Dutch = 0f,
            Lens = CameraLens.Default,
        };

    /// <summary>
    /// Interpolates between two camera states. Position uses
    /// <see cref="Vector3.Lerp(Vector3, Vector3, float)"/>, rotation uses
    /// <see cref="Quaternion.Slerp(Quaternion, Quaternion, float)"/> to avoid
    /// gimbal artifacts, and the scalar fields (Dutch and the lens's field of view, clip
    /// planes, sensor height, aperture, focus distance and blade rotation) are linearly
    /// interpolated. The lens's blade count is a whole number, so it switches from
    /// <paramref name="a"/>'s to <paramref name="b"/>'s at <paramref name="t"/> = 0.5.
    /// At <paramref name="t"/> = 0 the result equals <paramref name="a"/>; at
    /// <paramref name="t"/> = 1 it equals <paramref name="b"/>. Values outside [0, 1] are
    /// accepted so easing curves can overshoot.
    /// </summary>
    public static CameraState3D Lerp(in CameraState3D a, in CameraState3D b, float t)
    {
        CinemachineGuards.RequireCameraState3D(a, nameof(a));
        CinemachineGuards.RequireCameraState3D(b, nameof(b));
        CinemachineGuards.RequireInterpolationParameter(t, nameof(t));

        return new CameraState3D
        {
            Position = Vector3.Lerp(a.Position, b.Position, t),
            Rotation = Quaternion.Slerp(a.Rotation, b.Rotation, t),
            Dutch = LerpScalar(a.Dutch, b.Dutch, t),
            Lens = LerpLens(a.Lens, b.Lens, t),
        };
    }

    private static CameraLens LerpLens(in CameraLens a, in CameraLens b, float t) =>
        new(
            LerpScalar(a.FieldOfView, b.FieldOfView, t),
            LerpScalar(a.NearClip, b.NearClip, t),
            LerpScalar(a.FarClip, b.FarClip, t),
            LerpScalar(a.SensorHeight, b.SensorHeight, t),
            LerpScalar(a.Aperture, b.Aperture, t),
            LerpScalar(a.FocusDistance, b.FocusDistance, t),
            t < 0.5f ? a.BladeCount : b.BladeCount,
            LerpScalar(a.BladeRotation, b.BladeRotation, t)
        );

    private static float LerpScalar(float a, float b, float t) => a + (b - a) * t;
}
