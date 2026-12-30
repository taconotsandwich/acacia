namespace Acacia.Editor.Tilemap2D;

internal readonly record struct Tilemap2DTransformState(
    bool FlipHorizontal,
    bool FlipVertical,
    bool FlipDiagonal,
    byte Tint
);
