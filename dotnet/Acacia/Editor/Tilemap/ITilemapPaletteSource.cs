namespace Acacia.Editor.Tilemap;

internal interface ITilemapPaletteSource
{
    string Dimension { get; }
    IReadOnlyList<TilemapPaletteTile> PaletteTiles { get; }
    void ActivateFromPalette();
}
