#nullable enable
using System.Diagnostics.CodeAnalysis;
using System.Numerics;

namespace Acacia.Engine.Curves;

/// <summary>
/// A 2D spline: cubic Bezier segments through its <see cref="Points"/>, open or
/// <see cref="Closed"/>, sampled through the engine's native spline.
/// </summary>
/// <remarks>
/// A fraction gives each segment an equal share of [0, 1]; a distance is measured along
/// the curve. An open spline holds its ends past [0, 1] and its length; a closed one wraps.
/// A node carries a spline as its <c>Spline2D</c> component; <see cref="Of"/> copies it.
/// </remarks>
public sealed class Spline2D
{
    private const string FailureMessage = "Native Spline2D call failed";

    /// <summary>Stands in for the native spline where a host cannot reach the runtime's exports.</summary>
    internal static readonly AsyncLocal<ISpline2DQuery?> Query = new();

    private readonly SplinePoint2D[] _points = [];
    private readonly FfiSplinePoint2D[] _native = [];

    /// <summary>The points the spline runs through; setting them throws when a value is not finite.</summary>
    public IReadOnlyList<SplinePoint2D> Points
    {
        get => Array.AsReadOnly(_points);
        init
        {
            ArgumentNullException.ThrowIfNull(value);
            var points = value.ToArray();
            var native = ToNative(points);
            if (Query.Value is { } query)
                query.Validate(points);
            else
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
            if (Query.Value is { } query)
                return query.Length(_points, Closed);
            float length = 0f;
            fixed (FfiSplinePoint2D* points = _native)
                NativeErrors.ThrowIfFailed(
                    NativeMethods.acacia_spline2d_length((nint)points, Count, Flag(Closed), (nint)(&length)),
                    FailureMessage
                );
            return length;
        }
    }

    /// <summary>
    /// The position at <paramref name="fraction"/>; a spline without a segment holds its one point, or the origin.
    /// </summary>
    public Vector2 PositionAt(float fraction) => Sample(fraction, false).Position;

    /// <summary>
    /// The unit direction of travel at <paramref name="fraction"/>, zero where the spline does not move.
    /// </summary>
    public Vector2 TangentAt(float fraction) => Sample(fraction, false).Tangent;

    /// <summary>The angle of <see cref="TangentAt"/> from the +X axis, counterclockwise, in radians.</summary>
    public float RotationAt(float fraction) => Sample(fraction, false).Rotation;

    /// <summary>The position <paramref name="distance"/> along the curve.</summary>
    public Vector2 PositionAtDistance(float distance) => Sample(distance, true).Position;

    /// <summary>The unit direction of travel <paramref name="distance"/> along the curve.</summary>
    public Vector2 TangentAtDistance(float distance) => Sample(distance, true).Tangent;

    /// <summary>The angle of <see cref="TangentAtDistance"/> from the +X axis, in radians.</summary>
    public float RotationAtDistance(float distance) => Sample(distance, true).Rotation;

    /// <summary>The nearest place on the curve to <paramref name="position"/>; false without a segment.</summary>
    public unsafe bool TryClosestPoint(Vector2 position, out SplineNearest2D nearest)
    {
        RuntimeReferenceGuards.RequireFinite(position, nameof(position));
        if (Query.Value is { } query)
            return query.TryClosestPoint(_points, Closed, position, out nearest);
        byte found = 0;
        FfiSplineNearest2D native = default;
        fixed (FfiSplinePoint2D* points = _native)
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_spline2d_closest_point(
                    (nint)points,
                    Count,
                    Flag(Closed),
                    new Vec2 { X = position.X, Y = position.Y },
                    (nint)(&found),
                    (nint)(&native)
                ),
                FailureMessage
            );
        nearest = new SplineNearest2D(native.Fraction, ToVector(native.Position), native.Distance);
        return found != 0;
    }

    /// <summary>
    /// This spline with a point inserted at <paramref name="fraction"/> that leaves the curve's
    /// shape as it was; false without a segment or when the spline holds the most points it can.
    /// The new point follows the point its segment starts at.
    /// </summary>
    public unsafe bool TrySplit(float fraction, [NotNullWhen(true)] out Spline2D? split)
    {
        RuntimeReferenceGuards.RequireFinite(fraction, nameof(fraction));
        if (Query.Value is { } query)
        {
            var points = query.Split(_points, Closed, fraction);
            split = points.Length == 0 ? null : new Spline2D(points, ToNative(points), Closed);
            return split is not null;
        }
        var output = new FfiSplinePoint2D[_native.Length + 1];
        uint count = 0;
        fixed (FfiSplinePoint2D* points = _native)
        fixed (FfiSplinePoint2D* written = output)
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_spline2d_split(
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
        split = new Spline2D(FromNative(output), output, Closed);
        return true;
    }

    /// <summary>A copy of the <c>Spline2D</c> component <paramref name="entity"/> carries.</summary>
    public static unsafe Spline2D Of(Entity entity)
    {
        uint count = 0;
        byte closed = 0;
        NativeErrors.ThrowIfFailed(
            NativeMethods.acacia_spline2d_get(entity, 0, 0, (nint)(&count), (nint)(&closed)),
            FailureMessage
        );
        var native = new FfiSplinePoint2D[count];
        uint written = 0;
        fixed (FfiSplinePoint2D* points = native)
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_spline2d_get(entity, (nint)points, count, (nint)(&written), (nint)(&closed)),
                FailureMessage
            );
        if (written != count)
            throw new InvalidOperationException("Spline2D points changed during the read.");
        return new Spline2D(FromNative(native), native, closed != 0);
    }

    /// <summary>An open spline without points.</summary>
    public Spline2D() { }

    private Spline2D(SplinePoint2D[] points, FfiSplinePoint2D[] native, bool closed)
    {
        _points = points;
        _native = native;
        Closed = closed;
    }

    private uint Count => (uint)_native.Length;

    private unsafe (Vector2 Position, Vector2 Tangent, float Rotation) Sample(float at, bool byDistance)
    {
        RuntimeReferenceGuards.RequireFinite(at, byDistance ? "distance" : "fraction");
        if (Query.Value is { } query)
            return query.Sample(_points, Closed, at, byDistance);
        FfiSplineSample2D sample = default;
        fixed (FfiSplinePoint2D* points = _native)
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_spline2d_sample(
                    (nint)points,
                    Count,
                    Flag(Closed),
                    at,
                    Flag(byDistance),
                    (nint)(&sample)
                ),
                FailureMessage
            );
        return (ToVector(sample.Position), ToVector(sample.Tangent), sample.Rotation);
    }

    private static unsafe void Validate(FfiSplinePoint2D[] native)
    {
        fixed (FfiSplinePoint2D* points = native)
        {
            var status = NativeMethods.acacia_spline2d_validate((nint)points, (uint)native.Length);
            if (status != StatusCode.Ok)
                throw new ArgumentException(NativeErrors.Describe("Invalid spline points", status), nameof(Points));
        }
    }

    private static FfiSplinePoint2D[] ToNative(SplinePoint2D[] points)
    {
        var native = new FfiSplinePoint2D[points.Length];
        for (int index = 0; index < points.Length; index++)
            native[index] = points[index].ToNative();
        return native;
    }

    private static SplinePoint2D[] FromNative(FfiSplinePoint2D[] native)
    {
        var points = new SplinePoint2D[native.Length];
        for (int index = 0; index < native.Length; index++)
            points[index] = SplinePoint2D.FromNative(native[index]);
        return points;
    }

    private static Vector2 ToVector(Vec2 value) => new(value.X, value.Y);

    private static byte Flag(bool value) => value ? (byte)1 : (byte)0;
}
