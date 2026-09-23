#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Animation;

/// <summary>
/// How to interpolate between keyframes in an <see cref="AnimationCurve{T}"/>.
/// </summary>
/// <remarks>
/// Mirrors <c>crates/acacia-animation3d/src/curve.rs</c>'s <c>InterpolationMode</c>.
/// Spec: the design notes section 3.5.
/// </remarks>
public enum InterpolationMode : byte
{
    /// <summary>
    /// Hold each keyframe's value from its own time until the next keyframe (glTF STEP). The
    /// first keyframe's value holds before the curve and the last one's after it.
    /// </summary>
    Step = 0,

    /// <summary>Linear interpolation: lerp for vectors and floats, slerp for quaternions.</summary>
    Linear = 1,

    /// <summary>
    /// Cubic Catmull-Rom spline. For quaternions, falls back to slerp because Catmull-Rom
    /// in tangent space requires a SQUAD implementation; slerp produces C1-smooth results
    /// for typical animation data.
    /// </summary>
    CubicSpline = 2,
}

/// <summary>
/// A single keyframe: a value at a specific point in time (seconds from curve start).
/// </summary>
public readonly record struct Keyframe<T>(float Time, T Value);

/// <summary>
/// A sequence of keyframes with an interpolation mode. The fundamental building block for
/// storing animated values over time.
/// </summary>
/// <remarks>
/// <para>
/// Shared infrastructure used by skeletal animation (bone tracks, morph weights, root motion),
/// the property/timeline systems, and any other value that varies over time. See
/// the design notes section 22 item 3 -- the curve types are deliberately decoupled
/// from the skeletal pipeline.
/// </para>
/// <para>
/// Interpolated sampling lives in <see cref="AnimationCurveExtensions"/>; this class holds the
/// generic infrastructure (storage, segment lookup and stepped sampling) that is identical
/// across <c>T</c>.
/// </para>
/// <para>
/// Faithful port of <c>crates/acacia-animation3d/src/curve.rs</c>.
/// </para>
/// </remarks>
public sealed class AnimationCurve<T>
{
    private readonly Keyframe<T>[] _keyframes;

    /// <summary>
    /// Keyframes sorted by IEEE 754 total order on <see cref="Keyframe{T}.Time"/>. Stable across
    /// reconstructions of the same input set.
    /// </summary>
    public IReadOnlyList<Keyframe<T>> Keyframes => _keyframes;

    /// <summary>Interpolation mode applied between adjacent keyframes.</summary>
    public InterpolationMode Interpolation { get; }

    /// <summary>
    /// Duration of the curve: the last keyframe's time, or 0 if empty. Note that this is the
    /// time of the last keyframe under total order -- a NaN-time keyframe sorted to the end
    /// will surface as NaN here. Importers should reject NaN times before assets ship.
    /// </summary>
    public float Duration => _keyframes.Length == 0 ? 0f : _keyframes[^1].Time;

    /// <summary>
    /// Construct a curve from a set of keyframes. Keyframes are copied and re-sorted using
    /// IEEE 754 total order so malformed imported NaN times cannot panic the sampler.
    /// </summary>
    public AnimationCurve(IEnumerable<Keyframe<T>> keyframes, InterpolationMode interpolation)
    {
        ArgumentNullException.ThrowIfNull(keyframes);
        _keyframes = keyframes.ToArray();
        Array.Sort(_keyframes, static (a, b) => TotalCompare(a.Time, b.Time));
        Interpolation = interpolation;
    }

    /// <summary>
    /// Binary search for the segment containing <paramref name="time"/>.
    /// </summary>
    /// <returns>
    /// <c>(lower, alpha)</c> where <c>lower</c> is the index of the lower keyframe of the segment
    /// and <c>alpha</c> is the interpolation factor in <c>[0, 1]</c> within that segment.
    /// </returns>
    /// <remarks>
    /// Clamps to <c>[first, last]</c>. Before the first keyframe returns <c>(0, 0)</c>; at or past
    /// the last returns <c>(len - 2, 1)</c>. With one keyframe returns <c>(0, 0)</c>.
    /// Comparisons use IEEE 754 total order so NaN inputs do not throw.
    /// </remarks>
    public (int Lower, float Alpha) FindSegment(float time)
    {
        int len = _keyframes.Length;
        if (len <= 1) return (0, 0f);

        float first = _keyframes[0].Time;
        float last = _keyframes[len - 1].Time;

        // Total-order comparison: `time` not greater than first means clamp left.
        if (TotalCompare(time, first) <= 0) return (0, 0f);
        if (TotalCompare(time, last) >= 0) return (len - 2, 1f);

        // Find the first keyframe with time >= time.
        int upper = TotalLowerBound(_keyframes, time);
        int lower = upper == 0 ? 0
                  : upper >= len ? len - 2
                  : upper - 1;
        upper = lower + 1;

        float segStart = _keyframes[lower].Time;
        float segEnd = _keyframes[upper].Time;
        float segLen = segEnd - segStart;
        float alpha = segLen > 0f ? (time - segStart) / segLen : 0f;
        return (lower, alpha);
    }

    /// <summary>
    /// Stepped sample at <paramref name="time"/> (glTF STEP): the value of the last keyframe at
    /// or before it under the total order <see cref="FindSegment"/> uses, the first keyframe's
    /// value before the curve, and <c>default</c> for an empty curve.
    /// </summary>
    /// <remarks>
    /// Ignores <see cref="Interpolation"/> and needs no arithmetic on <typeparamref name="T"/>,
    /// so every <see cref="InterpolationMode.Step"/> sample and every value type that cannot
    /// interpolate share this one rule.
    /// </remarks>
    public T? SampleStep(float time)
    {
        if (_keyframes.Length == 0) return default;
        return _keyframes[Math.Max(TotalUpperBound(_keyframes, time) - 1, 0)].Value;
    }

    /// <summary>
    /// Total-order comparison matching Rust's <c>f32::total_cmp</c>. Treats <c>-0 &lt; +0</c>,
    /// orders NaNs by sign and payload, and returns a defined ordering for every pair.
    /// </summary>
    internal static int TotalCompare(float a, float b)
    {
        int ai = BitConverter.SingleToInt32Bits(a);
        int bi = BitConverter.SingleToInt32Bits(b);
        // Flip non-sign bits when the sign bit is set, so the resulting integers
        // compare in the same order as IEEE 754 totalOrder.
        ai ^= (int)((uint)(ai >> 31) >> 1);
        bi ^= (int)((uint)(bi >> 31) >> 1);
        return ai.CompareTo(bi);
    }

    private static int TotalLowerBound(Keyframe<T>[] keyframes, float time)
    {
        int lo = 0;
        int hi = keyframes.Length;
        while (lo < hi)
        {
            int mid = (int)(((uint)lo + (uint)hi) >> 1);
            if (TotalCompare(keyframes[mid].Time, time) < 0)
                lo = mid + 1;
            else
                hi = mid;
        }
        return lo;
    }

    // The number of keyframes at or before `time` under total order.
    private static int TotalUpperBound(Keyframe<T>[] keyframes, float time)
    {
        int lo = 0;
        int hi = keyframes.Length;
        while (lo < hi)
        {
            int mid = (int)(((uint)lo + (uint)hi) >> 1);
            if (TotalCompare(keyframes[mid].Time, time) <= 0)
                lo = mid + 1;
            else
                hi = mid;
        }
        return lo;
    }
}

/// <summary>
/// Closed-type sampling for <see cref="AnimationCurve{T}"/>. The float, Vector3 and Quaternion
/// overloads mirror Rust's <c>impl AnimationCurve&lt;f32&gt;</c>, <c>impl AnimationCurve&lt;Vec3&gt;</c>,
/// and <c>impl AnimationCurve&lt;Quat&gt;</c> blocks; the Vector2, Vector4 and Color overloads
/// serve managed property tracks only. Extension methods resolve at compile time, keeping the
/// call site uniform (<c>curve.Sample(t)</c>) and incurring zero dispatch cost.
/// </summary>
public static class AnimationCurveExtensions
{
    /// <summary>Sample a scalar curve at <paramref name="time"/>.</summary>
    public static float Sample(this AnimationCurve<float> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var kfs = curve.Keyframes;
        if (kfs.Count == 0) return 0f;
        if (kfs.Count == 1) return kfs[0].Value;

        var (idx, alpha) = curve.FindSegment(time);
        float a = kfs[idx].Value;
        float b = kfs[idx + 1].Value;

        return curve.Interpolation switch
        {
            InterpolationMode.Step => curve.SampleStep(time),
            InterpolationMode.Linear => a + (b - a) * alpha,
            InterpolationMode.CubicSpline => CatmullRom(
                idx > 0 ? kfs[idx - 1].Value : a,
                a,
                b,
                idx + 2 < kfs.Count ? kfs[idx + 2].Value : b,
                alpha),
            _ => a,
        };
    }

    /// <summary>Sample a two-component vector curve at <paramref name="time"/>.</summary>
    public static Vector2 Sample(this AnimationCurve<Vector2> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var kfs = curve.Keyframes;
        if (kfs.Count == 0) return Vector2.Zero;
        if (kfs.Count == 1) return kfs[0].Value;

        var (idx, alpha) = curve.FindSegment(time);
        Vector2 a = kfs[idx].Value;
        Vector2 b = kfs[idx + 1].Value;

        return curve.Interpolation switch
        {
            InterpolationMode.Step => curve.SampleStep(time),
            InterpolationMode.Linear => Vector2.Lerp(a, b, alpha),
            InterpolationMode.CubicSpline => CatmullRom(
                idx > 0 ? kfs[idx - 1].Value : a,
                a,
                b,
                idx + 2 < kfs.Count ? kfs[idx + 2].Value : b,
                alpha),
            _ => a,
        };
    }

    /// <summary>Sample a vector curve at <paramref name="time"/>.</summary>
    public static Vector3 Sample(this AnimationCurve<Vector3> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var kfs = curve.Keyframes;
        if (kfs.Count == 0) return Vector3.Zero;
        if (kfs.Count == 1) return kfs[0].Value;

        var (idx, alpha) = curve.FindSegment(time);
        Vector3 a = kfs[idx].Value;
        Vector3 b = kfs[idx + 1].Value;

        return curve.Interpolation switch
        {
            InterpolationMode.Step => curve.SampleStep(time),
            InterpolationMode.Linear => Vector3.Lerp(a, b, alpha),
            InterpolationMode.CubicSpline => CatmullRom(
                idx > 0 ? kfs[idx - 1].Value : a,
                a,
                b,
                idx + 2 < kfs.Count ? kfs[idx + 2].Value : b,
                alpha),
            _ => a,
        };
    }

    /// <summary>Sample a four-component vector curve at <paramref name="time"/>.</summary>
    public static Vector4 Sample(this AnimationCurve<Vector4> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var kfs = curve.Keyframes;
        if (kfs.Count == 0) return Vector4.Zero;
        if (kfs.Count == 1) return kfs[0].Value;

        var (idx, alpha) = curve.FindSegment(time);
        Vector4 a = kfs[idx].Value;
        Vector4 b = kfs[idx + 1].Value;

        return curve.Interpolation switch
        {
            InterpolationMode.Step => curve.SampleStep(time),
            InterpolationMode.Linear => Vector4.Lerp(a, b, alpha),
            InterpolationMode.CubicSpline => CatmullRom(
                idx > 0 ? kfs[idx - 1].Value : a,
                a,
                b,
                idx + 2 < kfs.Count ? kfs[idx + 2].Value : b,
                alpha),
            _ => a,
        };
    }

    /// <summary>
    /// Sample a quaternion curve at <paramref name="time"/>. Linear and CubicSpline both use
    /// shortest-path slerp; the SQUAD-based cubic equivalent is intentionally not implemented
    /// because slerp produces C1-smooth results for typical animation data and matches the
    /// behavior of the Rust reference implementation.
    /// </summary>
    public static Quaternion Sample(this AnimationCurve<Quaternion> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var kfs = curve.Keyframes;
        if (kfs.Count == 0) return Quaternion.Identity;
        if (kfs.Count == 1) return kfs[0].Value;

        var (idx, alpha) = curve.FindSegment(time);
        Quaternion a = kfs[idx].Value;
        Quaternion b = kfs[idx + 1].Value;

        return curve.Interpolation switch
        {
            InterpolationMode.Step => curve.SampleStep(time),
            // System.Numerics.Quaternion.Slerp already takes the shortest arc by negating one
            // operand when the dot product is negative; matches Rust's slerp_shortest helper.
            InterpolationMode.Linear => Quaternion.Slerp(a, b, alpha),
            InterpolationMode.CubicSpline => Quaternion.Slerp(a, b, alpha),
            _ => a,
        };
    }

    /// <summary>
    /// Sample a color curve at <paramref name="time"/>. Linear and CubicSpline interpolate in
    /// linear light, the same space timeline blending weights colors in, and clamp the result
    /// to the channel range <see cref="Color"/> accepts. Step returns keyframe colors unchanged.
    /// An empty curve samples as <see cref="Color.Clear"/>.
    /// </summary>
    public static Color Sample(this AnimationCurve<Color> curve, float time)
    {
        ArgumentNullException.ThrowIfNull(curve);
        var kfs = curve.Keyframes;
        if (kfs.Count == 0) return Color.Clear;
        if (kfs.Count == 1) return kfs[0].Value;

        var (idx, alpha) = curve.FindSegment(time);
        Color a = kfs[idx].Value;
        Color b = kfs[idx + 1].Value;

        return curve.Interpolation switch
        {
            InterpolationMode.Step => curve.SampleStep(time),
            InterpolationMode.Linear => LinearColor.ToColor(
                Vector4.Lerp(LinearColor.FromColor(a), LinearColor.FromColor(b), alpha)),
            InterpolationMode.CubicSpline => LinearColor.ToColor(CatmullRom(
                LinearColor.FromColor(idx > 0 ? kfs[idx - 1].Value : a),
                LinearColor.FromColor(a),
                LinearColor.FromColor(b),
                LinearColor.FromColor(idx + 2 < kfs.Count ? kfs[idx + 2].Value : b),
                alpha)),
            _ => a,
        };
    }

    private static float CatmullRom(float p0, float p1, float p2, float p3, float t)
    {
        float t2 = t * t;
        float t3 = t2 * t;
        return 0.5f * (
            (2f * p1)
            + (-p0 + p2) * t
            + (2f * p0 - 5f * p1 + 4f * p2 - p3) * t2
            + (-p0 + 3f * p1 - 3f * p2 + p3) * t3);
    }

    private static Vector2 CatmullRom(Vector2 p0, Vector2 p1, Vector2 p2, Vector2 p3, float t)
    {
        float t2 = t * t;
        float t3 = t2 * t;
        return (
            (p1 * 2f)
            + (-p0 + p2) * t
            + (p0 * 2f - p1 * 5f + p2 * 4f - p3) * t2
            + (-p0 + p1 * 3f - p2 * 3f + p3) * t3) * 0.5f;
    }

    private static Vector3 CatmullRom(Vector3 p0, Vector3 p1, Vector3 p2, Vector3 p3, float t)
    {
        float t2 = t * t;
        float t3 = t2 * t;
        return (
            (p1 * 2f)
            + (-p0 + p2) * t
            + (p0 * 2f - p1 * 5f + p2 * 4f - p3) * t2
            + (-p0 + p1 * 3f - p2 * 3f + p3) * t3) * 0.5f;
    }

    private static Vector4 CatmullRom(Vector4 p0, Vector4 p1, Vector4 p2, Vector4 p3, float t)
    {
        float t2 = t * t;
        float t3 = t2 * t;
        return (
            (p1 * 2f)
            + (-p0 + p2) * t
            + (p0 * 2f - p1 * 5f + p2 * 4f - p3) * t2
            + (-p0 + p1 * 3f - p2 * 3f + p3) * t3) * 0.5f;
    }
}

/// <summary>
/// The space curve interpolation and timeline blending mix <see cref="Color"/> values in.
/// The component colors a property track can bind (<c>SpriteRenderer.Color</c>,
/// <c>TextRenderer.Color</c>) are authored sRGB-encoded and decoded to linear by the renderer,
/// so RGB is decoded to linear light before any weighting and encoded back afterwards; alpha
/// is already linear and passes through. One conversion shared by both paths keeps a sampled
/// curve and a blend of such samples in agreement.
/// </summary>
internal static class LinearColor
{
    /// <summary>Decode an sRGB-encoded color to linear-light RGB with alpha in W.</summary>
    internal static Vector4 FromColor(Color color) =>
        new(Decode(color.R), Decode(color.G), Decode(color.B), color.A);

    /// <summary>
    /// Encode linear-light RGB back to sRGB. Channels are clamped to [0, 1] first so cubic
    /// overshoot and float rounding stay inside the range <see cref="Color"/> accepts.
    /// </summary>
    internal static Color ToColor(Vector4 linear) =>
        new(Encode(linear.X), Encode(linear.Y), Encode(linear.Z), Math.Clamp(linear.W, 0f, 1f));

    // IEC 61966-2-1 transfer functions, the ones the renderer decodes with. Evaluated in double
    // so a decode/encode round trip stays within one ulp and white stays exactly 1; float math
    // drifts by several ulps and encodes 1 as 0.99999994.
    private static float Decode(float encoded)
    {
        double c = encoded;
        return (float)(c <= 0.04045 ? c / 12.92 : Math.Pow((c + 0.055) / 1.055, 2.4));
    }

    private static float Encode(float linear)
    {
        double c = Math.Clamp(linear, 0f, 1f);
        return (float)(c <= 0.0031308 ? c * 12.92 : 1.055 * Math.Pow(c, 1.0 / 2.4) - 0.055);
    }
}
