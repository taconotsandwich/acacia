using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class TreeSerializerTests
{
    [Fact]
    public void Collections_RoundTrip()
    {
        var source = new TreeCollections
        {
            scores = new[] { 5, -6 },
            names = new List<string?> { "x", null },
            optional = new TreeAction?[]
            {
                null,
                new TreeAction { name = "kick", damageType = TreeDamage.Fire },
            },
            actions = new List<TreeAction>
            {
                new() { name = "jab", power = 2 },
            },
            stats = new Dictionary<string, TreeStats> { ["boss"] = new() { health = 900 } },
            maybes = new List<int?> { 1, null },
        };
        source.tags.Add("ALPHA-2");

        TreeCollections copy = TreeSerializer.Read<TreeCollections>(TreeSerializer.Write(source), TreeLoadMode.Strict);

        Assert.Equal(source.scores, copy.scores);
        Assert.Equal(source.names, copy.names);
        Assert.Equal(source.tags.Order(), copy.tags.Order());
        Assert.Same(StringComparer.OrdinalIgnoreCase, copy.tags.Comparer);
        Assert.Equal(source.numbers.Order(), copy.numbers.Order());
        Assert.Equal(source.damages.Order(), copy.damages.Order());
        Assert.Equal(source.costs, copy.costs);
        Assert.Same(StringComparer.OrdinalIgnoreCase, copy.costs.Comparer);
        Assert.Equal(source.resist, copy.resist);
        Assert.Equal(source.slots, copy.slots);
        Assert.Equal(source.flags, copy.flags);
        Assert.Equal(("jab", 2), (copy.actions[0].name, copy.actions[0].power));
        Assert.Null(copy.optional[0]);
        Assert.Equal(TreeDamage.Fire, copy.optional[1]!.damageType);
        Assert.Equal((900, 1f), (copy.stats["boss"].health, copy.stats["boss"].speed));
        Assert.Equal(source.maybes, copy.maybes);
    }

    [Fact]
    public void Collections_WriteSortedSetsAndEncodedKeys()
    {
        Dictionary<string, object> table = TreeSerializer.WriteTable(new TreeCollections());

        Assert.Equal(new List<object> { 3L, 1L, 2L }, table["scores"]);
        Assert.Equal(new List<object> { -2L, 7L, 10L }, table["numbers"]);
        Assert.Equal(new List<object> { "Alpha", "zeta" }, table["tags"]);
        Assert.Equal(new List<object> { "Blunt", "Ice" }, table["damages"]);
        Assert.Equal(new[] { "$$gold", "wood" }, ((Dictionary<string, object>)table["costs"]).Keys);
        Assert.Equal(new[] { "-1", "2" }, ((Dictionary<string, object>)table["slots"]).Keys);
        Assert.Equal(new[] { "18446744073709551615" }, ((Dictionary<string, object>)table["flags"]).Keys);
        Assert.Equal(new[] { "Fire" }, ((Dictionary<string, object>)table["resist"]).Keys);
    }

    [Theory]
    [InlineData("tags", "tags[1]")]
    [InlineData("numbers", "numbers[1]")]
    public void Collections_ADuplicateSetElementIsAnError(string field, string path)
    {
        object element = field == "tags" ? "a" : 4L;
        var table = new Dictionary<string, object>
        {
            [field] = new List<object> { element, element },
        };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeCollections>(table, TreeLoadMode.Strict));

        Assert.Equal(path, error.Path);
        Assert.Equal("the element appears twice.", error.Detail);
    }

    [Theory]
    [InlineData("costs", "$gold", "costs[\"$gold\"]", "starts with a single '$'")]
    [InlineData("slots", "02", "slots[\"02\"]", "canonical decimal")]
    [InlineData("slots", "3000000000", "slots[\"3000000000\"]", "Arithmetic operation resulted in an overflow.")]
    [InlineData("flags", "-1", "flags[\"-1\"]", "canonical decimal")]
    [InlineData("resist", "Lightning", "resist[\"Lightning\"]", "Lightning")]
    public void Collections_ABadDictionaryKeyNamesItsPath(string field, string key, string path, string detail)
    {
        object value = field switch
        {
            "costs" => 1L,
            "slots" => "x",
            "flags" => true,
            _ => 0.5,
        };
        var table = new Dictionary<string, object> { [field] = new Dictionary<string, object> { [key] = value } };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeCollections>(table, TreeLoadMode.Strict));

        Assert.Equal(path, error.Path);
        Assert.Contains(detail, error.Detail, StringComparison.Ordinal);
    }

    [Fact]
    public void Collections_AKeyThatDecodesTwiceIsAnError()
    {
        var table = new Dictionary<string, object>
        {
            ["resist"] = new Dictionary<string, object> { ["Fire"] = 1.0, ["fire"] = 2.0 },
        };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeCollections>(table, TreeLoadMode.Strict));

        Assert.Equal("resist[\"fire\"]", error.Path);
        Assert.Equal("the key appears twice.", error.Detail);
    }

    [Fact]
    public void Lenient_ABadElementKeepsTheWholeCollection()
    {
        var table = new Dictionary<string, object>
        {
            ["scores"] = new List<object> { 1L, "two" },
        };

        TreeCollections collections = Read<TreeCollections>(table, TreeLoadMode.Lenient);

        Assert.Equal(new[] { 3, 1, 2 }, collections.scores);
    }

    [Fact]
    public void Collections_ANullCollectionIsTheNullTable()
    {
        var source = new TreeCollections
        {
            scores = null!,
            names = null!,
            tags = null!,
            costs = null!,
        };

        Dictionary<string, object> table = TreeSerializer.WriteTable(source);
        TreeCollections copy = Read<TreeCollections>(table, TreeLoadMode.Strict);

        foreach (string field in new[] { "scores", "names", "tags", "costs" })
            AssertNull(table[field]);
        Assert.Null(copy.scores);
        Assert.Null(copy.names);
        Assert.Null(copy.tags);
        Assert.Null(copy.costs);
    }

    [Fact]
    public void Collections_IsNullSeesAWovenViewOverANullField()
    {
        ScriptThread.MarkCurrent();
        var owner = new DetachedReference();
        AcaciaScriptList<int> list = ScriptReferenceRuntime.CreateReferenceObjectListView<int>(
            owner,
            1,
            "List",
            IntTag,
            null,
            null,
            managedScratch: null
        );
        AcaciaScriptHashSet<int> set = ScriptReferenceRuntime.CreateReferenceObjectHashSetView<int>(
            owner,
            2,
            "Set",
            IntTag,
            null,
            null,
            managedScratch: null
        );
        AcaciaScriptDictionary<int, int> map = ScriptReferenceRuntime.CreateReferenceObjectDictionaryView<int, int>(
            owner,
            3,
            "Map",
            IntTag,
            IntTag,
            null,
            null,
            null,
            null,
            managedScratch: null
        );

        Assert.True(TreeWriter.IsNull(null));
        Assert.False(TreeWriter.IsNull(new List<int>()));
        Assert.Equal((true, true, true), (TreeWriter.IsNull(list), TreeWriter.IsNull(set), TreeWriter.IsNull(map)));

        ScriptReferenceRuntime.WriteReferenceObjectListView(owner, "List", list, new List<int> { 4 });
        ScriptReferenceRuntime.WriteReferenceObjectHashSetView(owner, "Set", set, new HashSet<int>());
        ScriptReferenceRuntime.WriteReferenceObjectDictionaryView(
            owner,
            "Map",
            map,
            new Dictionary<int, int> { [1] = 2 }
        );
        Assert.Equal((false, false, false), (TreeWriter.IsNull(list), TreeWriter.IsNull(set), TreeWriter.IsNull(map)));

        ScriptReferenceRuntime.WriteReferenceObjectListView(owner, "List", list, null);
        ScriptReferenceRuntime.WriteReferenceObjectHashSetView(owner, "Set", set, null);
        ScriptReferenceRuntime.WriteReferenceObjectDictionaryView(owner, "Map", map, null);
        Assert.Equal((true, true, true), (TreeWriter.IsNull(list), TreeWriter.IsNull(set), TreeWriter.IsNull(map)));
    }

    private const byte IntTag = 1;

    private sealed class DetachedReference : IAcaciaReferenceObject
    {
        public ReferenceTypeId AcaciaReferenceTypeId => new(1);

        public ReferenceLayoutId AcaciaReferenceLayoutId => new(1);

        public ReferenceAttachment AcaciaReferenceAttachment => default;

        public void CaptureAcaciaReferencePayload(AcaciaReferencePayloadWriter writer) =>
            throw new NotSupportedException();

        public void ClearAcaciaReferenceScratch() => throw new NotSupportedException();

        public void BindAcaciaReference(
            Entity entity,
            ReferenceTableOwnerId tableOwnerId,
            ReferenceId referenceId,
            ReferenceTypeId typeId,
            ReferenceLayoutId layoutId
        ) => throw new NotSupportedException();

        public void InvalidateAcaciaReference(
            Entity entity,
            ReferenceTableOwnerId tableOwnerId,
            ReferenceId referenceId,
            ReferenceTypeId typeId,
            ReferenceLayoutId layoutId
        ) => throw new NotSupportedException();
    }
}
