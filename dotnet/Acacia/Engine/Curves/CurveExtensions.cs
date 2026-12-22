#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Curves;

/// <summary>Closed-type sampling helpers for <see cref="Curve{T}"/> backing native evaluation.</summary>
[NoRustTwin("Closed-type sampling for the unconstrained Curve<T>. Rust samples through Curve<T: CurveValue>.")]
public static class CurveExtensions
{
    public static float Sample(this Curve<float> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        return curve.SampleNative(ValueShape.Float, time).X;
    }

    public static Vector2 Sample(this Curve<Vector2> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var v = curve.SampleNative(ValueShape.Vec2, time);
        return new Vector2(v.X, v.Y);
    }

    public static Vector3 Sample(this Curve<Vector3> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var v = curve.SampleNative(ValueShape.Vec3, time);
        return new Vector3(v.X, v.Y, v.Z);
    }

    public static Vector4 Sample(this Curve<Vector4> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var v = curve.SampleNative(ValueShape.Vec4, time);
        return new Vector4(v.X, v.Y, v.Z, v.W);
    }

    public static Quaternion Sample(this Curve<Quaternion> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var v = curve.SampleNative(ValueShape.Quat, time);
        return new Quaternion(v.X, v.Y, v.Z, v.W);
    }

    public static Color Sample(this Curve<Color> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var v = curve.SampleNative(ValueShape.Color, time);
        return new Color(v.X, v.Y, v.Z, v.W);
    }

    /// <summary>How fast the curve changes per unit of time at <paramref name="time"/>.</summary>
    public static float SampleDerivative(this Curve<float> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        return curve.SampleDerivativeNative(ValueShape.Float, time).X;
    }

    /// <summary>How fast the curve changes per unit of time at <paramref name="time"/>.</summary>
    public static Vector2 SampleDerivative(this Curve<Vector2> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var v = curve.SampleDerivativeNative(ValueShape.Vec2, time);
        return new Vector2(v.X, v.Y);
    }

    /// <summary>How fast the curve changes per unit of time at <paramref name="time"/>.</summary>
    public static Vector3 SampleDerivative(this Curve<Vector3> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var v = curve.SampleDerivativeNative(ValueShape.Vec3, time);
        return new Vector3(v.X, v.Y, v.Z);
    }

    /// <summary>How fast the curve changes per unit of time at <paramref name="time"/>.</summary>
    public static Vector4 SampleDerivative(this Curve<Vector4> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var v = curve.SampleDerivativeNative(ValueShape.Vec4, time);
        return new Vector4(v.X, v.Y, v.Z, v.W);
    }

    /// <summary>The angular velocity of the curve at <paramref name="time"/>, in radians per unit of
    /// time about each axis.</summary>
    public static Vector3 SampleDerivative(this Curve<Quaternion> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var v = curve.SampleDerivativeNative(ValueShape.Quat, time);
        return new Vector3(v.X, v.Y, v.Z);
    }

    /// <summary>How fast the curve's linear-light channels change per unit of time at
    /// <paramref name="time"/>.</summary>
    public static Vector4 SampleDerivative(this Curve<Color> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var v = curve.SampleDerivativeNative(ValueShape.Color, time);
        return new Vector4(v.X, v.Y, v.Z, v.W);
    }

    /// <summary>Evaluate the curve at a finite <paramref name="time"/>, or return false for a
    /// non-finite time or a curve without keys.</summary>
    public static bool TryEvaluate(this Curve<float> curve, float time, out float value) =>
        TryRead(curve, time, Sample, out value);

    /// <summary>Evaluate the curve at a finite <paramref name="time"/>, or return false for a
    /// non-finite time or a curve without keys.</summary>
    public static bool TryEvaluate(this Curve<Vector2> curve, float time, out Vector2 value) =>
        TryRead(curve, time, Sample, out value);

    /// <summary>Evaluate the curve at a finite <paramref name="time"/>, or return false for a
    /// non-finite time or a curve without keys.</summary>
    public static bool TryEvaluate(this Curve<Vector3> curve, float time, out Vector3 value) =>
        TryRead(curve, time, Sample, out value);

    /// <summary>Evaluate the curve at a finite <paramref name="time"/>, or return false for a
    /// non-finite time or a curve without keys.</summary>
    public static bool TryEvaluate(this Curve<Vector4> curve, float time, out Vector4 value) =>
        TryRead(curve, time, Sample, out value);

    /// <summary>Evaluate the curve at a finite <paramref name="time"/>, or return false for a
    /// non-finite time or a curve without keys.</summary>
    public static bool TryEvaluate(this Curve<Quaternion> curve, float time, out Quaternion value) =>
        TryRead(curve, time, Sample, out value);

    /// <summary>Evaluate the curve at a finite <paramref name="time"/>, or return false for a
    /// non-finite time or a curve without keys.</summary>
    public static bool TryEvaluate(this Curve<Color> curve, float time, out Color value) =>
        TryRead(curve, time, Sample, out value);

    private static bool TryRead<T>(Curve<T> curve, float time, Func<Curve<T>, float, T> sample, out T value)
        where T : struct
    {
        ArgumentNullException.ThrowIfNull(curve);
        bool readable = curve.CanEvaluate(time);
        value = readable ? sample(curve, time) : default;
        return readable;
    }
}
