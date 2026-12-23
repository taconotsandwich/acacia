using System.Numerics;

namespace Acacia.Editor.Terrain2D;

/// <summary>What the editor host's <c>Spline2D.Sample</c> route answers.</summary>
internal readonly record struct EditorSpline2DSample(Vector2 Position, Vector2 Tangent, float Rotation);
