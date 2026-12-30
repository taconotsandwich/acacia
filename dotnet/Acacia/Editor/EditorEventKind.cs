namespace Acacia.Editor;

internal enum EditorEventKind
{
    PlayModeChanged,
    SelectionChanged,
    WorldChanged,
    UndoChanged,
    BuildStarted,
    BuildFinished,
    AssetsChanged,
    HierarchyChanged,
    ConsoleEntryReceived,
    ProfilerFrameReceived,
    Terrain2DPointSelectionChanged,
    TilemapBrushChanged,
}
