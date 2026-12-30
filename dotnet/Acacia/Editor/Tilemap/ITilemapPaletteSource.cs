namespace Acacia.Editor.Tilemap;

internal interface ITilemapPaletteSource
{
    string Dimension { get; }
    IReadOnlyList<TilemapPaletteTile> PaletteTiles { get; }
    IReadOnlyList<TilemapAutoTileSetInfo> AutoTileSets { get; }
    void ActivateFromPalette();
}
