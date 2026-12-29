namespace Acacia.Editor.Tilemap;

internal static class TilemapPaintToolHost
{
    private static readonly Dictionary<string, ITilemapPaletteTransformSection> SectionsMap = new(
        StringComparer.Ordinal
    );

    internal static ITilemapPaletteSource? ActiveSource { get; private set; }
    internal static event Action? ContentChanged;

    internal static IReadOnlyCollection<ITilemapPaletteTransformSection> Sections => SectionsMap.Values;

    internal static void RegisterSection(ITilemapPaletteTransformSection section) =>
        SectionsMap[section.Dimension] = section;

    internal static void UnregisterSection(ITilemapPaletteTransformSection section)
    {
        if (SectionsMap.TryGetValue(section.Dimension, out var current) && ReferenceEquals(current, section))
            SectionsMap.Remove(section.Dimension);
    }

    internal static void SetActive(ITilemapPaletteSource source)
    {
        ActiveSource = source;
        ContentChanged?.Invoke();
    }

    internal static void ClearActive(ITilemapPaletteSource source)
    {
        if (ReferenceEquals(ActiveSource, source))
            ActiveSource = null;
        ContentChanged?.Invoke();
    }

    internal static void NotifyContentChanged() => ContentChanged?.Invoke();

    internal static string ResolveNewDataPath(string dimension, string name)
    {
        string stem = string.Concat(
                name.Select(character => char.IsLetterOrDigit(character) || character is '-' or '_' ? character : '-')
            )
            .Trim('-');
        if (stem.Length == 0)
            stem = "Tilemap";
        return EditorApi.Invoke<string>(
            RouteIds.EDITOR_SESSION_TILEMAP_RESOLVE_TILE_DATA_PATH,
            EditorApi.Arg("dimension", dimension),
            EditorApi.Arg("stem", stem)
        );
    }
}
