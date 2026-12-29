namespace Acacia.Editor.Tilemap;

internal interface ITilemapPaletteTransformSection
{
    string Dimension { get; }
    string ContainerId { get; }
    void Bind(EditorGui content);
    void Refresh(EditorDocument document);
}
