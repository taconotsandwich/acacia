using System.Numerics;

namespace Acacia.Engine.Cinemachine;

/// <summary>
/// The 2D camera state flowing through the Cinemachine2D pipeline.
/// </summary>
public struct CameraState2D
{
    /// <summary>World-space camera position.</summary>
    public Vector2 Position;

    /// <summary>World-space camera rotation, in radians.</summary>
    public float Rotation;

    /// <summary>Orthographic zoom factor. Larger values zoom in.</summary>
    public float Zoom;

    /// <summary>RGBA background color used by the 2D camera.</summary>
    public Vector4 Background;

    /// <summary>Per-axis position damping hint for downstream stages.</summary>
    public Vector2 PositionDamping;

    /// <summary>Rotation damping hint, in radians.</summary>
    public float RotationDamping;

    /// <summary>Undamped position, exposed for extensions that need the raw target.</summary>
    public Vector2 RawPosition;

    /// <summary>Undamped rotation, in radians.</summary>
    public float RawRotation;

    /// <summary>A sensible identity state matching Camera2D defaults.</summary>
    public static CameraState2D Default => new()
    {
        Position = Vector2.Zero,
        Rotation = 0f,
        Zoom = 1f,
        Background = new Vector4(0f, 0f, 0f, 1f),
        PositionDamping = Vector2.Zero,
        RotationDamping = 0f,
        RawPosition = Vector2.Zero,
        RawRotation = 0f,
    };

    /// <summary>
    /// Interpolates between two 2D camera states. Rotation uses shortest-arc
    /// interpolation in radians.
    /// </summary>
    public static CameraState2D Lerp(in CameraState2D a, in CameraState2D b, float t)
    {
        return new CameraState2D
        {
            Position = Vector2.Lerp(a.Position, b.Position, t),
            Rotation = LerpAngle(a.Rotation, b.Rotation, t),
            Zoom = LerpScalar(a.Zoom, b.Zoom, t),
            Background = Vector4.Lerp(a.Background, b.Background, t),
            PositionDamping = Vector2.Lerp(a.PositionDamping, b.PositionDamping, t),
            RotationDamping = LerpScalar(a.RotationDamping, b.RotationDamping, t),
            RawPosition = Vector2.Lerp(a.RawPosition, b.RawPosition, t),
            RawRotation = LerpAngle(a.RawRotation, b.RawRotation, t),
        };
    }

    private static float LerpScalar(float a, float b, float t) => a + (b - a) * t;

    private static float LerpAngle(float a, float b, float t)
    {
        return a + ShortestAngleDelta(a, b) * t;
    }

    private static float ShortestAngleDelta(float from, float to)
    {
        const float Tau = MathF.PI * 2f;
        float delta = (to - from) % Tau;
        if (delta > MathF.PI)
            delta -= Tau;
        if (delta < -MathF.PI)
            delta += Tau;
        return delta;
    }
}
