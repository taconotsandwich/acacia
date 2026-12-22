using System.Numerics;

namespace Acacia.Engine.Curves;

/// <summary>
/// The nearest place on a <see cref="Spline2D"/> to a position: its <see cref="Fraction"/>
/// along the spline, its <see cref="Position"/>, and its <see cref="Distance"/> from the
/// position asked about.
/// </summary>
public readonly record struct SplineNearest2D(float Fraction, Vector2 Position, float Distance);
