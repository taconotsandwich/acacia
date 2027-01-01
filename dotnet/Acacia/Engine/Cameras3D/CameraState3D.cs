using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Cameras3D;

/// <summary>
/// The fundamental data unit flowing through the Cinemachine pipeline. Every
/// pipeline stage (Body, Aim, Noise, Extensions) reads and writes a
/// <see cref="CameraState3D"/>, and the Brain blends between two of them. An unset state is <see cref="Default"/>.
/// </summary>
public struct CameraState3D
{
    private Quaternion? _rotation;

    /// <summary>World-space camera position.</summary>
    public Vector3 Position { get; set; }

    /// <summary>World-space camera orientation. The identity unless set.</summary>
    public Quaternion Rotation
    {
        readonly get => _rotation ?? Quaternion.Identity;
        set => _rotation = Unset.Store(value, Quaternion.Identity);
    }

    /// <summary>Roll angle ("Dutch tilt"), in radians.</summary>
    public float Dutch { get; set; }

    /// <summary>The lens: field of view, clip planes, sensor, aperture, focus and aperture blades.</summary>
    public CameraLens Lens { get; set; }

    /// <summary>
    /// A sensible identity state: zero position, identity rotation and the default lens,
    /// a 60 degree vertical field of view between conventional clip planes.
    /// </summary>
    public static CameraState3D Default => default;

    /// <summary>
    /// Interpolates between two camera states. Position uses linear interpolation,
    /// rotation uses <see cref="Quaternion.Slerp(Quaternion, Quaternion, float)"/> to
    /// avoid gimbal artifacts, and the scalar fields (Dutch and the lens's field of
    /// view, clip planes, sensor height, aperture, focus distance, blade rotation
    /// and blade curvature) are linearly interpolated. The lens's blade count is a whole number, so it
    /// switches from <paramref name="a"/>'s to <paramref name="b"/>'s at
    /// <paramref name="t"/> = 0.5. At <paramref name="t"/> = 0 the result equals
    /// <paramref name="a"/>; at <paramref name="t"/> = 1 it equals <paramref name="b"/>.
    /// Values outside [0, 1] are accepted so easing curves can overshoot; finite
    /// overshoot saturates lens values to their allowed ranges and keeps
    /// <see cref="CameraLens.FarClip"/> beyond <see cref="CameraLens.NearClip"/>.
    /// </summary>
    public static CameraState3D Lerp(in CameraState3D a, in CameraState3D b, float t)
    {
        CinemachineGuards.RequireCameraState3D(a, nameof(a));
        CinemachineGuards.RequireCameraState3D(b, nameof(b));
        CinemachineGuards.RequireInterpolationParameter(t, nameof(t));

        return new CameraState3D
        {
            Position = new Vector3(
                CameraBlendCore.LerpFinite(a.Position.X, b.Position.X, t),
                CameraBlendCore.LerpFinite(a.Position.Y, b.Position.Y, t),
                CameraBlendCore.LerpFinite(a.Position.Z, b.Position.Z, t)
            ),
            Rotation = LerpRotation(a.Rotation, b.Rotation, t),
            Dutch = CameraBlendCore.LerpFinite(a.Dutch, b.Dutch, t),
            Lens = LerpLens(a.Lens, b.Lens, t),
        };
    }

    private static Quaternion LerpRotation(Quaternion a, Quaternion b, float t)
    {
        Quaternion qa = Quaternion.Normalize(a);
        Quaternion qb = Quaternion.Normalize(b);
        Quaternion result = Quaternion.Slerp(qa, qb, t);
        float lengthSquared = result.LengthSquared();
        if (
            float.IsFinite(result.X)
            && float.IsFinite(result.Y)
            && float.IsFinite(result.Z)
            && float.IsFinite(result.W)
            && float.IsFinite(lengthSquared)
            && lengthSquared > 0f
        )
        {
            return result;
        }
        return t < 0.5f ? qa : qb;
    }

    private static CameraLens LerpLens(in CameraLens a, in CameraLens b, float t)
    {
        (float nearClip, float farClip) = CameraBlendCore.LerpClipPlanes(
            a.NearClip,
            a.FarClip,
            b.NearClip,
            b.FarClip,
            t
        );
        return new CameraLens
        {
            FieldOfView = CameraBlendCore.LerpPositive(a.FieldOfView, b.FieldOfView, t, CameraBlendCore.MaxFieldOfView),
            NearClip = nearClip,
            FarClip = farClip,
            SensorHeight = CameraBlendCore.LerpPositive(a.SensorHeight, b.SensorHeight, t),
            Aperture = CameraBlendCore.LerpPositive(a.Aperture, b.Aperture, t),
            FocusDistance = CameraBlendCore.LerpPositive(a.FocusDistance, b.FocusDistance, t),
            BladeCount = t < 0.5f ? a.BladeCount : b.BladeCount,
            BladeRotation = CameraBlendCore.LerpFinite(a.BladeRotation, b.BladeRotation, t),
            BladeCurvature = Math.Clamp(CameraBlendCore.LerpFinite(a.BladeCurvature, b.BladeCurvature, t), 0f, 1f),
        };
    }
}
