using System.Numerics;

namespace Acacia.Engine.Curves;

/// <summary>
/// The nearest place on a <see cref="Spline3D"/> to a position: its <see cref="Fraction"/>
/// along the spline, its <see cref="Position"/>, and its <see cref="Distance"/> from the
/// position asked about.
/// </summary>
public readonly record struct SplineNearest3D(float Fraction, Vector3 Position, float Distance);
