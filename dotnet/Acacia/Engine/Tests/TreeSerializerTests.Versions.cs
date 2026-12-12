using Acacia.Engine.Serialization;
using Xunit;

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
    [NonSerialized] public List<string> calls = new();
    [NonSerialized] public List<string> names = new();
    [NonSerialized] public string? rawMood;
    [NonSerialized] public bool moodAsEnum;
    [NonSerialized] public bool levelAsText;
    [NonSerialized] public TreeQuiet? quiet;

    void IUpgradable.Upgrade(int fromVersion, StoredFields stored)
    {
        calls.Add($"upgrade {fromVersion} level {level}");
        names = stored.Names.Order(StringComparer.Ordinal).ToList();
        if (fromVersion < 2 && stored.TryGet("rank", out int rank))
            level = rank * 10;
        if (stored.TryGet("legacyTitles", out List<string>? legacy))
            titles.AddRange(legacy!);
        stored.TryGet("mood", out rawMood);
        moodAsEnum = stored.TryGet("mood", out TreeWeather _);
        levelAsText = stored.TryGet("level", out string? _);
        Stored.TryGetAny(stored, "quiet", out quiet);
    }

    void ISerializationCallbacks.OnAfterLoad() => calls.Add("load");
}

/// <summary>Version 2 without <see cref="IUpgradable"/>: an older tree keeps the initializers.</summary>
[Serializable, Version(2)]
public struct TreeStat
{
    public int value;
    public int bonus;
}

/// <summary>Uses the default version and drops unknown keys.</summary>
[Serializable, IgnoreUnknownKeys]
public sealed class TreeLoose
{
    public int value = 7;
}

/// <summary>Version 1 with <see cref="IUpgradable"/>, upgraded in place as a struct root.</summary>
[Serializable, Version(1)]
public struct TreeKeeper : IUpgradable
{
    public int kept;

    void IUpgradable.Upgrade(int fromVersion, StoredFields stored)
    {
        if (stored.TryGet("old", out int old))
            kept = old;
    }
}

/// <summary>Asks for a type no tree field can hold.</summary>
[Serializable, Version(1)]
public sealed class TreeOddUpgrade : IUpgradable
{
    void IUpgradable.Upgrade(int fromVersion, StoredFields stored) => stored.TryGet("queue", out Queue<int>? _);
}

internal static class Stored
{
    /// <summary>A call whose type argument is open where it is written, so no reader is generated for it.</summary>
    public static bool TryGetAny<T>(StoredFields stored, string name, out T? value) => stored.TryGet(name, out value);
}

/// <summary>
/// <c>[Version]</c> and <see cref="IUpgradable"/>: a type with a nondefault version stores it in
/// <c>$version</c>; a newer stored version fails a strict read and leaves a lenient one
/// as it was; <c>Upgrade</c> runs after the known fields with every stored key.
/// </summary>
public partial class TreeSerializerTests
{
    [Fact]
    public void Versions_ADefaultVersionTypeStoresNoVersion()
    {
        Assert.False(TreeSerializer.WriteTable(new TreeQuiet()).ContainsKey("$version"));
        Assert.False(TreeSerializer.WriteTable(new TreeLoose()).ContainsKey("$version"));
    }

    [Fact]
    public void Versions_AnotherVersionIsStoredInItsOwnTable()
    {
        Dictionary<string, object> table = TreeSerializer.WriteTable(new TreeHero());

        Assert.Equal(3L, table["$version"]);
        Assert.Equal(2L, Assert.IsType<Dictionary<string, object>>(table["stat"])["$version"]);
    }

    [Fact]
    public void Versions_AWrittenValueReadsBackAtItsOwnVersion()
    {
        var hero = new TreeHero { level = 4, stat = new TreeStat { value = 2, bonus = 1 } };

        TreeHero read = TreeSerializer.Read<TreeHero>(TreeSerializer.Write(hero), TreeLoadMode.Strict);

        Assert.Equal((4, 2, 1), (read.level, read.stat.value, read.stat.bonus));
        Assert.Equal(new[] { "upgrade 3 level 4", "load" }, read.calls);
    }

    [Fact]
    public void Versions_ANewerStoredVersionIsAStrictError()
    {
        var error = Assert.Throws<TreeValueException>(() => Read<TreeHero>(Hero(4, ("level", 9L)), TreeLoadMode.Strict));

        Assert.Equal(("$version", "version 4 is newer than 3, the newest this build reads."), (error.Path, error.Detail));
    }

    [Fact]
    public void Versions_ANewerVersionOfANestedValueNamesItsPath()
    {
        var table = Hero(3, ("stat", new Dictionary<string, object> { ["$version"] = 5L, ["value"] = 1L }));

        var error = Assert.Throws<TreeValueException>(() => Read<TreeHero>(table, TreeLoadMode.Strict));

        Assert.Equal("stat.$version", error.Path);
    }

    [Fact]
    public void Versions_ANewerStoredVersionLeavesALenientReadAsItWas()
    {
        TreeHero hero = Read<TreeHero>(Hero(4, ("level", 9L)), TreeLoadMode.Lenient);

        Assert.Equal(1, hero.level);
        Assert.Empty(hero.calls);
    }

    [Fact]
    public void Versions_ANewerNestedVersionKeepsTheNestedInitializerInLenientMode()
    {
        var table = Hero(3, ("level", 2L), ("stat", new Dictionary<string, object> { ["$version"] = 5L, ["value"] = 1L }));

        TreeHero hero = Read<TreeHero>(table, TreeLoadMode.Lenient);

        Assert.Equal((2, 7), (hero.level, hero.stat.value));
    }

    [Theory]
    [InlineData(-1L)]
    [InlineData("2")]
    public void Versions_AVersionIsANonnegativeInteger(object version)
    {
        var table = new Dictionary<string, object> { ["$version"] = version };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeHero>(table, TreeLoadMode.Strict));

        Assert.Equal("$version", error.Path);
    }

    [Fact]
    public void Versions_AnUnversionedTypeRejectsANewerStoredVersion()
    {
        var table = new Dictionary<string, object> { ["$version"] = TreeReader.DefaultVersion + 1L, ["value"] = 1L };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeQuiet>(table, TreeLoadMode.Strict));

        Assert.Equal(("$version", $"version {TreeReader.DefaultVersion + 1} is newer than {TreeReader.DefaultVersion}, the newest this build reads."), (error.Path, error.Detail));
    }

    [Fact]
    public void Versions_ATypeThatIgnoresUnknownKeysStillRejectsANewerStoredVersion()
    {
        var table = new Dictionary<string, object> { ["$version"] = TreeReader.DefaultVersion + 1L, ["value"] = 1L };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeLoose>(table, TreeLoadMode.Strict));

        Assert.Equal(("$version", $"version {TreeReader.DefaultVersion + 1} is newer than {TreeReader.DefaultVersion}, the newest this build reads."), (error.Path, error.Detail));
    }

    [Fact]
    public void Versions_ANewerStoredVersionKeepsAnUnversionedTypesInitializersInLenientMode()
    {
        var table = new Dictionary<string, object> { ["$version"] = TreeReader.DefaultVersion + 1L, ["value"] = 3L };

        Assert.Equal(1, Read<TreeQuiet>(table, TreeLoadMode.Lenient).value);
        Assert.Equal(7, Read<TreeLoose>(table, TreeLoadMode.Lenient).value);
    }

    [Fact]
    public void Versions_TheExplicitDefaultVersionReadsOnAnUnversionedType()
    {
        TreeQuiet quiet = Read<TreeQuiet>(new Dictionary<string, object> { ["$version"] = (long)TreeReader.DefaultVersion, ["value"] = 3L }, TreeLoadMode.Strict);

        Assert.Equal(3, quiet.value);
    }

    [Fact]
    public void Versions_AnOlderVersionWithoutUpgradeKeepsTheInitializers()
    {
        var table = Hero(3, ("stat", new Dictionary<string, object> { ["value"] = 4L }));

        TreeHero hero = Read<TreeHero>(table, TreeLoadMode.Strict);

        Assert.Equal((4, 0), (hero.stat.value, hero.stat.bonus));
    }

    [Fact]
    public void Versions_AnOlderVersionWithoutUpgradeStillRejectsUnknownKeys()
    {
        var table = Hero(3, ("stat", new Dictionary<string, object> { ["$version"] = 1L, ["old"] = 4L }));

        var error = Assert.Throws<TreeValueException>(() => Read<TreeHero>(table, TreeLoadMode.Strict));

        Assert.Equal(("stat.old", "unknown key."), (error.Path, error.Detail));
    }

    [Fact]
    public void Versions_UpgradeRunsAfterTheKnownFieldsAndBeforeOnAfterLoad()
    {
        TreeHero hero = Read<TreeHero>(new Dictionary<string, object> { ["level"] = 5L }, TreeLoadMode.Strict);

        Assert.Equal(new[] { $"upgrade {TreeReader.DefaultVersion} level 5", "load" }, hero.calls);
    }

    [Fact]
    public void Versions_UpgradeGetsTheStoredVersion()
    {
        TreeHero hero = Read<TreeHero>(Hero(2, ("rank", 4L)), TreeLoadMode.Strict);

        Assert.Equal("upgrade 2 level 1", hero.calls[0]);
        Assert.Equal(1, hero.level);
    }

    [Fact]
    public void Versions_StoredFieldsHoldsTheUnknownKeysWhichAreThenDropped()
    {
        var table = new Dictionary<string, object>
        {
            ["level"] = 2L,
            ["rank"] = 4L,
            ["legacyTitles"] = new List<object> { "brave", "quick" },
        };

        TreeHero hero = Read<TreeHero>(table, TreeLoadMode.Strict);

        Assert.Equal(40, hero.level);
        Assert.Equal(new[] { "brave", "quick" }, hero.titles);
        Assert.Equal(new[] { "legacyTitles", "level", "rank" }, hero.names);
    }

    [Fact]
    public void Versions_StoredFieldsLeavesOutTheReservedKeys()
    {
        TreeHero hero = Read<TreeHero>(Hero(3, ("level", 2L)), TreeLoadMode.Strict);

        Assert.Equal(new[] { "level" }, hero.names);
    }

    [Fact]
    public void Versions_TryGetConvertsByTheStrictRules()
    {
        TreeHero hero = Read<TreeHero>(new Dictionary<string, object> { ["level"] = 2L, ["rank"] = "4" }, TreeLoadMode.Strict);

        Assert.Equal(2, hero.level);
        Assert.False(hero.levelAsText);
    }

    [Fact]
    public void Versions_AnUnknownEnumNameIsLeftForUpgrade()
    {
        var table = new Dictionary<string, object>
        {
            ["mood"] = "Hail",
            ["forecast"] = new List<object> { "Snow", "Sleet" },
            ["level"] = 3L,
        };

        TreeHero hero = Read<TreeHero>(table, TreeLoadMode.Strict);

        Assert.Equal((TreeWeather.Clear, 3), (hero.mood, hero.level));
        Assert.Empty(hero.forecast);
        Assert.Equal(("Hail", false), (hero.rawMood, hero.moodAsEnum));
    }

    [Fact]
    public void Versions_AnUnknownEnumNameInANestedTypeIsStillAnError()
    {
        var table = new Dictionary<string, object>
        {
            ["renamed"] = new Dictionary<string, object> { ["weather"] = "Hail" },
        };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeHero>(table, TreeLoadMode.Strict));

        Assert.Equal("renamed.weather", error.Path);
    }

    [Fact]
    public void Versions_OtherBadValuesAreStillErrors()
    {
        var error = Assert.Throws<TreeValueException>(
            () => Read<TreeHero>(new Dictionary<string, object> { ["level"] = "high" }, TreeLoadMode.Strict));

        Assert.Equal("level", error.Path);
    }

    [Fact]
    public void Versions_AStructIsUpgradedInPlace()
    {
        TreeKeeper keeper = Read<TreeKeeper>(new Dictionary<string, object> { ["old"] = 6L }, TreeLoadMode.Strict);

        Assert.Equal(6, keeper.kept);
    }

    [Fact]
    public void Versions_TryGetWithAnOpenTypeArgumentReadsARegisteredType()
    {
        var table = new Dictionary<string, object> { ["quiet"] = new Dictionary<string, object> { ["value"] = 8L } };

        TreeHero hero = Read<TreeHero>(table, TreeLoadMode.Strict);

        Assert.Equal(8, hero.quiet!.value);
    }

    [Fact]
    public void Versions_TryGetOfATypeNoFieldCanHoldIsAnError()
    {
        var table = new Dictionary<string, object> { ["queue"] = new List<object> { 1L } };

        var error = Assert.Throws<InvalidOperationException>(() => Read<TreeOddUpgrade>(table, TreeLoadMode.Strict));

        Assert.Contains("System.Collections.Generic.Queue`1[System.Int32]", error.Message, StringComparison.Ordinal);
    }

    private static Dictionary<string, object> Hero(long version, params (string Key, object Value)[] fields)
    {
        var table = new Dictionary<string, object> { ["$version"] = version };
        foreach ((string key, object value) in fields)
            table[key] = value;
        return table;
    }
}
