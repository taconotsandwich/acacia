using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor.Tilemap3D;

internal readonly record struct Tilemap3DTransformState(
    CellOrientation Orientation,
    CellAxis FloorAxis,
    int FloorLevel
);
