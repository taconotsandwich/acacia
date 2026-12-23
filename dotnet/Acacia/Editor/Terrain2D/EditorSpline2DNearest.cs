using System.Numerics;

namespace Acacia.Editor.Terrain2D;

/// <summary>What the editor host's <c>Spline2D.ClosestPoint</c> route answers.</summary>
internal readonly record struct EditorSpline2DNearest(bool Found, float Fraction, Vector2 Position, float Distance);
