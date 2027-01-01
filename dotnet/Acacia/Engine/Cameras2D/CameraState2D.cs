using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Cameras2D;

/// <summary>
/// The 2D camera state flowing through the Cinemachine2D pipeline. An unset state is <see cref="Default"/>.
/// </summary>
public struct CameraState2D
{
    private float? _zoom;
    private Color? _clearColor;

    /// <summary>World-space camera position.</summary>
    public Vector2 Position { get; set; }

    /// <summary>World-space camera rotation, in radians.</summary>
    public float Rotation { get; set; }

    /// <summary>Orthographic zoom factor. Larger values zoom in. 1 unless set.</summary>
    public float Zoom
    {
        readonly get => _zoom ?? 1f;
        set => _zoom = Unset.Store(value, 1f);
    }

    /// <summary>The color the 2D camera clears to. Black unless set.</summary>
    public Color ClearColor
    {
        readonly get => _clearColor ?? Color.Black;
        set => _clearColor = Unset.Store(value, Color.Black);
    }

    /// <summary>A sensible identity state matching Camera2D defaults.</summary>
    public static CameraState2D Default => default;

    /// <summary>
    /// Interpolates between two 2D camera states. Rotation uses shortest-arc
    /// interpolation in radians. Values outside [0, 1] are accepted so easing
    /// curves can overshoot; finite overshoot saturates <see cref="Zoom"/> to the
    /// positive finite range, and <see cref="ClearColor"/>, which cannot leave
    /// [0, 1], holds the end color instead.
    /// </summary>
    public static CameraState2D Lerp(in CameraState2D a, in CameraState2D b, float t)
    {
        CinemachineGuards.RequireCameraState2D(a, nameof(a));
        CinemachineGuards.RequireCameraState2D(b, nameof(b));
        CinemachineGuards.RequireInterpolationParameter(t, nameof(t));

        return new CameraState2D
        {
            Position = new Vector2(
                CameraBlendCore.LerpFinite(a.Position.X, b.Position.X, t),
                CameraBlendCore.LerpFinite(a.Position.Y, b.Position.Y, t)
            ),
            Rotation = LerpAngle(a.Rotation, b.Rotation, t),
            Zoom = CameraBlendCore.LerpPositive(a.Zoom, b.Zoom, t),
            ClearColor = LerpColor(a.ClearColor, b.ClearColor, t),
        };
    }

    private static float LerpScalar(float a, float b, float t) => a + (b - a) * t;

    private static Color LerpColor(Color a, Color b, float t)
    {
        float clamped = Math.Clamp(t, 0f, 1f);
        return new Color(
            LerpChannel(a.R, b.R, clamped),
            LerpChannel(a.G, b.G, clamped),
            LerpChannel(a.B, b.B, clamped),
            LerpChannel(a.A, b.A, clamped)
        );
    }

    // Rounding can carry a channel a hair past the end it moves toward.
    private static float LerpChannel(float a, float b, float t) => Math.Clamp(LerpScalar(a, b, t), 0f, 1f);

    private static float LerpAngle(float a, float b, float t)
    {
        double value = (double)a + ShortestAngleDelta(a, b) * t;
        return (float)Math.Clamp(value, -float.MaxValue, float.MaxValue);
    }

    private static double ShortestAngleDelta(float from, float to)
    {
        const double tau = Math.PI * 2.0;
        double delta = ((double)to - from) % tau;
        if (delta > Math.PI)
            delta -= tau;
        if (delta < -Math.PI)
            delta += tau;
        return delta;
    }
}
