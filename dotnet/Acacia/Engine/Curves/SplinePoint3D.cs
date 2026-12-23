using System.Numerics;

namespace Acacia.Engine.Curves;

/// <summary>
/// One point of a <see cref="Spline3D"/>: where it is, the handles the curve arrives and
/// leaves along, relative to it, how <see cref="Mode"/> shapes them, and the
/// <see cref="Roll"/> in radians that turns the spline's up direction about the curve here.
/// </summary>
public readonly record struct SplinePoint3D(
    Vector3 Position,
    Vector3 InTangent = default,
    Vector3 OutTangent = default,
    SplineTangentMode Mode = SplineTangentMode.Linear,
    float Roll = 0f
)
{
    internal FfiSplinePoint3D ToNative() =>
        new()
        {
            Position = new Vec3
            {
                X = Position.X,
                Y = Position.Y,
                Z = Position.Z,
            },
            InTangent = new Vec3
            {
                X = InTangent.X,
                Y = InTangent.Y,
                Z = InTangent.Z,
            },
            OutTangent = new Vec3
            {
                X = OutTangent.X,
                Y = OutTangent.Y,
                Z = OutTangent.Z,
            },
            Roll = Roll,
            Mode = (byte)Mode,
        };

    internal static SplinePoint3D FromNative(FfiSplinePoint3D point) =>
        new(
            new Vector3(point.Position.X, point.Position.Y, point.Position.Z),
            new Vector3(point.InTangent.X, point.InTangent.Y, point.InTangent.Z),
            new Vector3(point.OutTangent.X, point.OutTangent.Y, point.OutTangent.Z),
            (SplineTangentMode)point.Mode,
            point.Roll
        );
}
