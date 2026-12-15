using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public enum TreeWeather
{
    Clear,
    [FormerlyNamed("Rainy", "Drizzle")] Rain,
    Snow,
}

public interface ITreeSpell
{
}

[Serializable, FormerlyNamed("Acacia.Engine.Tests.TreeFireball")]
public sealed class TreeFlameBolt : ITreeSpell
{
    public int power;
}

public interface ITreeCharm<T>
{
}

[Serializable, FormerlyNamed("Acacia.Engine.Tests.TreeShine")]
public sealed class TreeGlow<T> : ITreeCharm<T>
{
    public T? strength;
}

[Serializable]
public sealed class TreeRenamed
{
    [FormerlyNamed("gold", "money")] public int coins;
    public TreeWeather weather;
    public Dictionary<TreeWeather, int> days = new();
    public HashSet<TreeWeather> seen = new();
    [Reference] public ITreeSpell? spell;
    [Reference] public ITreeCharm<int>? charm;
}

public sealed class TreeSpellBook : AcaciaDataAsset
{
    [Reference] public ITreeSpell? spell;
}

/// <summary>
/// <c>[FormerlyNamed]</c>: a stored old field key fills its field, an old full type name
/// resolves its type, and an old enum member name reads as its member.
/// </summary>
public partial class TreeSerializerTests
{
    [Theory]
    [InlineData("gold")]
    [InlineData("money")]
    public void FormerNames_AnOldFieldKeyFillsTheField(string key)
    {
        TreeRenamed renamed = Read<TreeRenamed>(new Dictionary<string, object> { [key] = 5L }, TreeLoadMode.Strict);

        Assert.Equal(5, renamed.coins);
    }

    [Fact]
    public void FormerNames_TheCurrentKeyWinsAndTheOldOnesAreDropped()
    {
        var table = new Dictionary<string, object> { ["coins"] = 7L, ["gold"] = 5L, ["money"] = "not read" };

        TreeRenamed renamed = Read<TreeRenamed>(table, TreeLoadMode.Strict);

        Assert.Equal(7, renamed.coins);
    }

    [Fact]
    public void FormerNames_AWriteUsesTheCurrentNames()
    {
        Dictionary<string, object> table = TreeSerializer.WriteTable(new TreeRenamed { coins = 3, weather = TreeWeather.Rain });

        Assert.Equal((3L, "Rain"), (table["coins"], table["weather"]));
        Assert.False(table.ContainsKey("gold"));
    }

    [Fact]
    public void FormerNames_AnOldTypeNameResolvesTheReference()
    {
        var table = new Dictionary<string, object>
        {
            ["spell"] = new Dictionary<string, object> { ["$type"] = "Acacia.Engine.Tests.TreeFireball", ["power"] = 4L },
            ["charm"] = new Dictionary<string, object> { ["$type"] = "Acacia.Engine.Tests.TreeShine<System.Int32>", ["strength"] = 2L },
        };

        TreeRenamed renamed = Read<TreeRenamed>(table, TreeLoadMode.Strict);

        Assert.Equal(4, Assert.IsType<TreeFlameBolt>(renamed.spell).power);
        Assert.Equal(2, Assert.IsType<TreeGlow<int>>(renamed.charm).strength);
    }

    [Fact]
    public void FormerNames_AnOldEnumMemberNameReadsAsTheMember()
    {
        var table = new Dictionary<string, object>
        {
            ["weather"] = "Rainy",
            ["days"] = new Dictionary<string, object> { ["Drizzle"] = 2L, ["Snow"] = 1L },
            ["seen"] = new List<object> { "rainy", "Clear" },
        };

        TreeRenamed renamed = Read<TreeRenamed>(table, TreeLoadMode.Strict);

        Assert.Equal(TreeWeather.Rain, renamed.weather);
        Assert.Equal(new Dictionary<TreeWeather, int> { [TreeWeather.Rain] = 2, [TreeWeather.Snow] = 1 }, renamed.days);
        Assert.Equal(new HashSet<TreeWeather> { TreeWeather.Rain, TreeWeather.Clear }, renamed.seen);
    }

    [Fact]
    public void FormerNames_AnUnknownEnumNameIsStillAnError()
    {
        var error = Assert.Throws<TreeValueException>(
            () => Read<TreeRenamed>(new Dictionary<string, object> { ["weather"] = "Hail" }, TreeLoadMode.Strict));

        Assert.Equal(("weather", "'Hail' is not a TreeWeather member."), (error.Path, error.Detail));
    }

    [Theory]
    [InlineData("TreeFireball")]
    [InlineData("Acacia.Engine.Tests.TreeFireball")]
    public void FormerNames_ADataAssetTypeKeyTakesTheOldShortOrFullName(string type)
    {
        var table = new Dictionary<string, object>
        {
            ["spell"] = new Dictionary<string, object> { ["type"] = type, ["power"] = 6L },
        };
        TreeSpellBook book = null!;

        TreeSerializer.ReadDataAsset(ref book, table);

        Assert.Equal(6, Assert.IsType<TreeFlameBolt>(book.spell).power);
    }
}
