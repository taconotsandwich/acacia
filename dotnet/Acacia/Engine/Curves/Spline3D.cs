#nullable enable
using System.Diagnostics.CodeAnalysis;
using System.Numerics;

namespace Acacia.Engine.Curves;

/// <summary>
/// A 3D spline: cubic Bezier segments through its <see cref="Points"/>, open or
/// <see cref="Closed"/>, with a roll at each point that turns its up direction about the
/// curve, sampled through the engine's native spline.
/// </summary>
/// <remarks>
/// A fraction gives each segment an equal share of [0, 1]; a distance is measured along
/// the curve. An open spline holds its ends past [0, 1] and its length; a closed one wraps.
/// A node carries a spline as its <c>Spline3D</c> component; <see cref="Of"/> copies it.
/// </remarks>
public sealed class Spline3D
{
    private const string FailureMessage = "Native Spline3D call failed";

    private readonly SplinePoint3D[] _points = [];
    private readonly FfiSplinePoint3D[] _native = [];

    /// <summary>The points the spline runs through; setting them throws when a value is not finite.</summary>
    public IReadOnlyList<SplinePoint3D> Points
    {
        get => Array.AsReadOnly(_points);
        init
        {
            ArgumentNullException.ThrowIfNull(value);
            var points = value.ToArray();
            var native = ToNative(points);
            Validate(native);
            _points = points;
            _native = native;
        }
    }

    /// <summary>Whether a segment joins the last point back to the first.</summary>
    public bool Closed { get; init; }

    /// <summary>How many segments the points form: none below two points.</summary>
    public int SegmentCount =>
        _points.Length < 2 ? 0
        : Closed ? _points.Length
        : _points.Length - 1;

    /// <summary>The length of the curve.</summary>
    public unsafe float Length
    {
        get
        {
            float length = 0f;
            fixed (FfiSplinePoint3D* points = _native)
                NativeErrors.ThrowIfFailed(
                    NativeMethods.acacia_spline3d_length((nint)points, Count, Flag(Closed), (nint)(&length)),
                    FailureMessage
                );
            return length;
        }
    }

    /// <summary>
    /// The position at <paramref name="fraction"/>; a spline without a segment holds its one point, or the origin.
    /// </summary>
    public Vector3 PositionAt(float fraction) => ToVector(Sample(fraction, false).Position);

    /// <summary>
    /// The unit direction of travel at <paramref name="fraction"/>, zero where the spline does not move.
    /// </summary>
    public Vector3 TangentAt(float fraction) => ToVector(Sample(fraction, false).Tangent);

    /// <summary>
    /// The orientation at <paramref name="fraction"/>: +Z along <see cref="TangentAt"/>, +Y as
    /// near world up as the tangent allows (world +X when the tangent runs up or down), then
    /// turned about the tangent by the roll blended between the segment's points.
    /// </summary>
    public Quaternion RotationAt(float fraction) => ToQuaternion(Sample(fraction, false).Rotation);

    /// <summary>The position <paramref name="distance"/> along the curve.</summary>
    public Vector3 PositionAtDistance(float distance) => ToVector(Sample(distance, true).Position);

    /// <summary>The unit direction of travel <paramref name="distance"/> along the curve.</summary>
    public Vector3 TangentAtDistance(float distance) => ToVector(Sample(distance, true).Tangent);

    /// <summary>
    /// The orientation <paramref name="distance"/> along the curve, as <see cref="RotationAt"/> gives it.
    /// </summary>
    public Quaternion RotationAtDistance(float distance) => ToQuaternion(Sample(distance, true).Rotation);

    /// <summary>The nearest place on the curve to <paramref name="position"/>; false without a segment.</summary>
    public unsafe bool TryClosestPoint(Vector3 position, out SplineNearest3D nearest)
    {
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        byte found = 0;
        FfiSplineNearest3D native = default;
        fixed (FfiSplinePoint3D* points = _native)
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_spline3d_closest_point(
                    (nint)points,
                    Count,
                    Flag(Closed),
                    new Vec3
                    {
                        X = position.X,
                        Y = position.Y,
                        Z = position.Z,
                    },
                    (nint)(&found),
                    (nint)(&native)
                ),
                FailureMessage
            );
        nearest = new SplineNearest3D(native.Fraction, ToVector(native.Position), native.Distance);
        return found != 0;
    }

    /// <summary>
    /// This spline with a point inserted at <paramref name="fraction"/> that leaves the curve's
    /// shape as it was; false without a segment or when the spline holds the most points it can.
    /// The new point follows the point its segment starts at and takes the roll blended between them.
    /// </summary>
    public unsafe bool TrySplit(float fraction, [NotNullWhen(true)] out Spline3D? split)
    {
        RuntimeReferenceGuards.RequireFinite(fraction, nameof(fraction));
        var output = new FfiSplinePoint3D[_native.Length + 1];
        uint count = 0;
        fixed (FfiSplinePoint3D* points = _native)
        fixed (FfiSplinePoint3D* written = output)
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_spline3d_split(
                    (nint)points,
                    Count,
                    Flag(Closed),
                    fraction,
                    (nint)written,
                    (uint)output.Length,
                    (nint)(&count)
                ),
                FailureMessage
            );
        if (count == 0)
        {
            split = null;
            return false;
        }
        split = new Spline3D(FromNative(output), output, Closed);
        return true;
    }

    /// <summary>A copy of the <c>Spline3D</c> component <paramref name="entity"/> carries.</summary>
    public static unsafe Spline3D Of(Entity entity)
    {
        uint count = 0;
        byte closed = 0;
        NativeErrors.ThrowIfFailed(
            NativeMethods.acacia_spline3d_get(entity, 0, 0, (nint)(&count), (nint)(&closed)),
            FailureMessage
        );
        var native = new FfiSplinePoint3D[count];
        uint written = 0;
        fixed (FfiSplinePoint3D* points = native)
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_spline3d_get(entity, (nint)points, count, (nint)(&written), (nint)(&closed)),
                FailureMessage
            );
        if (written != count)
            throw new InvalidOperationException("Spline3D points changed during the read.");
        return new Spline3D(FromNative(native), native, closed != 0);
    }

    /// <summary>An open spline without points.</summary>
    public Spline3D() { }

    private Spline3D(SplinePoint3D[] points, FfiSplinePoint3D[] native, bool closed)
    {
        _points = points;
        _native = native;
        Closed = closed;
    }

    private uint Count => (uint)_native.Length;

    private unsafe FfiSplineSample3D Sample(float at, bool byDistance)
    {
        RuntimeReferenceGuards.RequireFinite(at, byDistance ? "distance" : "fraction");
        FfiSplineSample3D sample = default;
        fixed (FfiSplinePoint3D* points = _native)
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_spline3d_sample(
                    (nint)points,
                    Count,
                    Flag(Closed),
                    at,
                    Flag(byDistance),
                    (nint)(&sample)
                ),
                FailureMessage
            );
        return sample;
    }

    private static unsafe void Validate(FfiSplinePoint3D[] native)
    {
        fixed (FfiSplinePoint3D* points = native)
        {
            var status = NativeMethods.acacia_spline3d_validate((nint)points, (uint)native.Length);
            if (status != StatusCode.Ok)
                throw new ArgumentException(NativeErrors.Describe("Invalid spline points", status), nameof(Points));
        }
    }

    private static FfiSplinePoint3D[] ToNative(SplinePoint3D[] points)
    {
        var native = new FfiSplinePoint3D[points.Length];
        for (int index = 0; index < points.Length; index++)
            native[index] = points[index].ToNative();
        return native;
    }

    private static SplinePoint3D[] FromNative(FfiSplinePoint3D[] native)
    {
        var points = new SplinePoint3D[native.Length];
        for (int index = 0; index < native.Length; index++)
            points[index] = SplinePoint3D.FromNative(native[index]);
        return points;
    }

    private static Vector3 ToVector(Vec3 value) => new(value.X, value.Y, value.Z);

    private static Quaternion ToQuaternion(Quat value) => new(value.X, value.Y, value.Z, value.W);

    private static byte Flag(bool value) => value ? (byte)1 : (byte)0;
}
