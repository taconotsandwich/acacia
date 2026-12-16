using System.Numerics;
using Acacia.Engine.Cameras;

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

    /// <summary>Vertical field of view, in degrees.</summary>
    public float FieldOfView;

    /// <summary>Near clip plane distance.</summary>
    public float NearClip;

    /// <summary>Far clip plane distance.</summary>
    public float FarClip;

    /// <summary>Roll angle ("Dutch tilt"), in degrees.</summary>
    public float Dutch;

    /// <summary>
    /// A sensible identity state: zero position, identity rotation, a 60 degree
    /// vertical FOV and conventional clip planes.
    /// </summary>
    public static CameraState3D Default =>
        new CameraState3D
        {
            Position = Vector3.Zero,
            Rotation = Quaternion.Identity,
            FieldOfView = 60f,
            NearClip = 0.1f,
            FarClip = 1000f,
            Dutch = 0f,
        };

    /// <summary>
    /// Interpolates between two camera states. Position uses
    /// <see cref="Vector3.Lerp(Vector3, Vector3, float)"/>, rotation uses
    /// <see cref="Quaternion.Slerp(Quaternion, Quaternion, float)"/> to avoid
    /// gimbal artifacts, and the scalar fields (FOV, clip planes, Dutch) are linearly
    /// interpolated. At <paramref name="t"/> = 0 the result equals
    /// <paramref name="a"/>; at <paramref name="t"/> = 1 it equals <paramref name="b"/>.
    /// Values outside [0, 1] are accepted so easing curves can overshoot.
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
            FieldOfView = LerpScalar(a.FieldOfView, b.FieldOfView, t),
            NearClip = LerpScalar(a.NearClip, b.NearClip, t),
            FarClip = LerpScalar(a.FarClip, b.FarClip, t),
            Dutch = LerpScalar(a.Dutch, b.Dutch, t),
        };
    }

    private static float LerpScalar(float a, float b, float t) => a + (b - a) * t;
}
