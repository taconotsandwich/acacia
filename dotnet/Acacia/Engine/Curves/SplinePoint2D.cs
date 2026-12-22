using System.Numerics;

namespace Acacia.Engine.Curves;

/// <summary>
/// One point of a <see cref="Spline2D"/>: where it is, the handles the curve arrives and
/// leaves along, relative to it, and how <see cref="Mode"/> shapes them.
/// </summary>
public readonly record struct SplinePoint2D(
    Vector2 Position,
    Vector2 InTangent = default,
    Vector2 OutTangent = default,
    SplineTangentMode Mode = SplineTangentMode.Linear
)
{
    internal FfiSplinePoint2D ToNative() =>
        new()
        {
            Position = new Vec2 { X = Position.X, Y = Position.Y },
            InTangent = new Vec2 { X = InTangent.X, Y = InTangent.Y },
            OutTangent = new Vec2 { X = OutTangent.X, Y = OutTangent.Y },
            Mode = (byte)Mode,
        };

    internal static SplinePoint2D FromNative(FfiSplinePoint2D point) =>
        new(
            new Vector2(point.Position.X, point.Position.Y),
            new Vector2(point.InTangent.X, point.InTangent.Y),
            new Vector2(point.OutTangent.X, point.OutTangent.Y),
            (SplineTangentMode)point.Mode
        );
}
