using Acacia.Engine.Terrain2D;

namespace Acacia.Editor.Terrain2D;

/// <summary>The answer of the Terrain2D split style route: where the point goes and its style.</summary>
internal readonly record struct EditorTerrain2DSplitStyle(bool Found, int Index, ShapePointStyle Style);
