using System.Numerics;

namespace Acacia.Engine.Cinemachine;

/// <summary>
/// The fundamental data unit flowing through the Cinemachine pipeline. Every
/// pipeline stage (Body, Aim, Noise, Extensions) reads and writes a
/// <see cref="CameraState"/>, and the Brain blends between two of them.
/// </summary>
public struct CameraState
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

    /// <summary>Per-axis position damping hint for downstream stages.</summary>
    public Vector3 PositionDamping;

    /// <summary>Per-axis rotation damping hint (euler), for downstream stages.</summary>
    public Vector3 RotationDamping;

    /// <summary>Undamped position, exposed for extensions that need the raw target.</summary>
    public Vector3 RawPosition;

    /// <summary>Undamped rotation, exposed for extensions that need the raw target.</summary>
    public Quaternion RawRotation;

    /// <summary>
    /// A sensible identity state: zero position, identity rotation, a 60 degree
    /// vertical FOV and conventional clip planes. Damping hints are zero.
    /// </summary>
    public static CameraState Default => new CameraState
    {
        Position = Vector3.Zero,
        Rotation = Quaternion.Identity,
        FieldOfView = 60f,
        NearClip = 0.1f,
        FarClip = 1000f,
        Dutch = 0f,
        PositionDamping = Vector3.Zero,
        RotationDamping = Vector3.Zero,
        RawPosition = Vector3.Zero,
        RawRotation = Quaternion.Identity,
    };

    /// <summary>
    /// Interpolates between two camera states. Position fields use
    /// <see cref="Vector3.Lerp(Vector3, Vector3, float)"/>, rotation fields use
    /// <see cref="Quaternion.Slerp(Quaternion, Quaternion, float)"/> to avoid
    /// gimbal artifacts, and the scalar fields (FOV, clip planes, Dutch) plus the
    /// damping vectors are linearly interpolated. At <paramref name="t"/> = 0 the
    /// result equals <paramref name="a"/>; at <paramref name="t"/> = 1 it equals
    /// <paramref name="b"/>.
    /// </summary>
    public static CameraState Lerp(in CameraState a, in CameraState b, float t)
    {
        return new CameraState
        {
            Position = Vector3.Lerp(a.Position, b.Position, t),
            Rotation = Quaternion.Slerp(a.Rotation, b.Rotation, t),
            FieldOfView = LerpScalar(a.FieldOfView, b.FieldOfView, t),
            NearClip = LerpScalar(a.NearClip, b.NearClip, t),
            FarClip = LerpScalar(a.FarClip, b.FarClip, t),
            Dutch = LerpScalar(a.Dutch, b.Dutch, t),
            PositionDamping = Vector3.Lerp(a.PositionDamping, b.PositionDamping, t),
            RotationDamping = Vector3.Lerp(a.RotationDamping, b.RotationDamping, t),
            RawPosition = Vector3.Lerp(a.RawPosition, b.RawPosition, t),
            RawRotation = Quaternion.Slerp(a.RawRotation, b.RawRotation, t),
        };
    }

    private static float LerpScalar(float a, float b, float t) => a + (b - a) * t;
}
