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
}
