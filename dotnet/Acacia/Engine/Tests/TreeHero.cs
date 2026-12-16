namespace Acacia.Engine.Tests;

/// <summary>Version 3, upgraded from older trees: it records each hook it sees.</summary>
[Serializable, Version(3)]
public sealed class TreeHero : IUpgradable, ISerializationCallbacks
{
    public int level = 1;
    public TreeWeather mood = TreeWeather.Clear;
    public List<TreeWeather> forecast = new();
    public List<string> titles = new();
    public TreeStat stat = new() { value = 7 };
    public TreeRenamed? renamed;

    [NonSerialized]
    public List<string> calls = new();

    [NonSerialized]
    public List<string> names = new();

    [NonSerialized]
    public string? rawMood;

    [NonSerialized]
    public bool moodAsEnum;

    [NonSerialized]
    public bool levelAsText;

    [NonSerialized]
    public TreeQuiet? quiet;

    void IUpgradable.Upgrade(int fromVersion, StoredFields stored)
    {
        calls.Add($"upgrade {fromVersion} level {level}");
        names = stored.Names.Order(StringComparer.Ordinal).ToList();
        if (fromVersion < 2 && stored.TryGet("rank", out int rank))
            level = rank * 10;
        if (stored.TryGet("legacy_titles", out List<string>? legacy))
            titles.AddRange(legacy!);
        stored.TryGet("mood", out rawMood);
        moodAsEnum = stored.TryGet("mood", out TreeWeather _);
        levelAsText = stored.TryGet("level", out string? _);
        Stored.TryGetAny(stored, "quiet", out quiet);
    }

    void ISerializationCallbacks.OnAfterLoad() => calls.Add("load");
}
