using Acacia.Engine.Terrain2D;

namespace Acacia.Editor;

internal readonly record struct EditorShapeOutlineNearest(bool Found, int Segment, float T, float Distance);
