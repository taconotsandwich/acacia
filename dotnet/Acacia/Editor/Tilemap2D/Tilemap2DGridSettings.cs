namespace Acacia.Editor.Tilemap2D;

internal readonly record struct Tilemap2DGridSettings(
    int TileWidth,
    int TileHeight,
    string Projection,
    string StaggerAxis,
    string StaggerIndex,
    uint HexSideLength
);
