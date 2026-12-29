using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <c>[Reference]</c> fields hold graphs: the first occurrence of an object carries
/// <c>$id</c> and <c>$type</c>, every later one is <c>{"$ref": id}</c>.
/// </summary>
public partial class TreeSerializerTests
{
    private const string DashType = "Acacia.Engine.Tests.TreeDash";
    private const string ChainType = "Acacia.Engine.Tests.TreeChain";

    [Fact]
    public void References_WriteIdsInByteOrder()
    {
        var dash = new TreeDash { distance = 4f };
        var chain = new TreeChain { label = "c", next = dash };
        var book = new TreeAbilityBook { first = chain, second = dash };
        book.all.Add(null);
        book.all.Add(dash);

        Dictionary<string, object> table = TreeSerializer.WriteTable(book);

        // Fields are written in key order: all, first, named, second.
        Assert.Equal(
            new List<object>
            {
                Null(),
                new Dictionary<string, object>
                {
                    ["$id"] = 1L,
                    ["$type"] = DashType,
                    ["distance"] = 4.0,
                },
            },
            table["all"]
        );
        Assert.Equal(
            new Dictionary<string, object>
            {
                ["$id"] = 2L,
                ["$type"] = ChainType,
                ["label"] = "c",
                ["next"] = Ref(1),
            },
            table["first"]
        );
        Assert.Equal(Ref(1), table["second"]);
    }

    [Fact]
    public void References_SharedObjectsAndCyclesRoundTrip()
    {
        var head = new TreeChain { label = "head" };
        var tail = new TreeChain { label = "tail", next = head };
        head.next = tail;
        var dash = new TreeDash();
        var book = new TreeAbilityBook { first = head, second = dash };
        book.all.Add(dash);
        book.all.Add(tail);
        book.named["$self"] = head;

        TreeAbilityBook copy = TreeSerializer.Read<TreeAbilityBook>(TreeSerializer.Write(book), TreeLoadMode.Strict);

        var copyHead = Assert.IsType<TreeChain>(copy.first);
        var copyTail = Assert.IsType<TreeChain>(copyHead.next);
        Assert.Equal(("head", "tail"), (copyHead.label, copyTail.label));
        Assert.Same(copyHead, copyTail.next);
        Assert.Same(copy.second, copy.all[0]);
        Assert.Same(copyTail, copy.all[1]);
        Assert.Same(copyHead, copy.named["$self"]);
    }

    [Fact]
    public void References_AWriteRejectsATypeTheModelDoesNotList()
    {
        var error = Assert.Throws<TreeValueException>(() =>
            TreeSerializer.Write(new TreeAbilityBook { second = new TreeBlink() })
        );

        Assert.Equal("second", error.Path);
        Assert.Contains(
            "is not a known [Reference] implementation of 'Acacia.Engine.Tests.ITreeAbility'",
            error.Detail,
            StringComparison.Ordinal
        );
    }

    [Fact]
    public void Strict_AnUnknownReferenceTypeNamesItsPath()
    {
        var table = new Dictionary<string, object>
        {
            ["all"] = new List<object> { Object(1, DashType), Object(2, "Game.Missing") },
        };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeAbilityBook>(table, TreeLoadMode.Strict));

        Assert.Equal("all[1]", error.Path);
        Assert.Equal(
            "'Game.Missing' is not a known [Reference] implementation of 'Acacia.Engine.Tests.ITreeAbility'.",
            error.Detail
        );
    }

    [Fact]
    public void Lenient_AnUnknownReferenceTypeReadsAsNull()
    {
        var table = new Dictionary<string, object>
        {
            ["all"] = new List<object> { Object(1, DashType), Object(2, "Game.Missing"), Ref(2) },
            ["first"] = Object(3, "Game.Missing"),
        };

        TreeAbilityBook book = Read<TreeAbilityBook>(table, TreeLoadMode.Lenient);

        Assert.Null(book.first);
        Assert.Equal(3, book.all.Count);
        Assert.IsType<TreeDash>(book.all[0]);
        Assert.Null(book.all[1]);
        Assert.Null(book.all[2]);
    }

    [Theory]
    [InlineData("second", "'$ref' 7 names no object in the tree.")]
    [InlineData("first", "A [Reference] object needs a '$type' key.")]
    public void Strict_ABrokenGraphNamesItsPath(string path, string detail)
    {
        var table = new Dictionary<string, object>
        {
            ["first"] = path == "first" ? new Dictionary<string, object> { ["$id"] = 1L } : Object(1, DashType),
            ["second"] = Ref(7),
        };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeAbilityBook>(table, TreeLoadMode.Strict));

        Assert.Equal(path, error.Path);
        Assert.Equal(detail, error.Detail);
    }

    [Fact]
    public void Strict_AReusedIdIsAnError()
    {
        var table = new Dictionary<string, object>
        {
            ["first"] = Object(1, DashType),
            ["second"] = Object(1, DashType),
        };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeAbilityBook>(table, TreeLoadMode.Strict));

        Assert.Equal("second", error.Path);
        Assert.Equal("'$id' 1 appears twice.", error.Detail);
    }

    [Fact]
    public void Strict_ARefBeforeAReusedIdIsAnError()
    {
        var table = new Dictionary<string, object>
        {
            ["all"] = new List<object> { Ref(1) },
            ["first"] = Object(1, DashType),
            ["second"] = Object(1, DashType),
        };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeAbilityBook>(table, TreeLoadMode.Strict));

        Assert.Equal("all[0]", error.Path);
        Assert.Equal("'$id' 1 appears twice.", error.Detail);
    }

    [Fact]
    public void References_AnObjectWithoutAnIdReads()
    {
        var table = new Dictionary<string, object>
        {
            ["first"] = new Dictionary<string, object> { ["$type"] = ChainType, ["label"] = "solo" },
        };

        TreeAbilityBook book = Read<TreeAbilityBook>(table, TreeLoadMode.Strict);

        Assert.Equal("solo", Assert.IsType<TreeChain>(book.first).label);
    }

    [Fact]
    public void References_ASetWritesTheSameBytesWhateverOrderItWasFilledIn()
    {
        static TreeAbilitySet Fill(params int[] order)
        {
            ITreeAbility[] abilities =
            [
                new TreeDash { distance = 1f },
                new TreeDash { distance = 2f },
                new TreeChain
                {
                    label = "c",
                    next = new TreeDash { distance = 3f },
                },
            ];
            var value = new TreeAbilitySet();
            foreach (int index in order)
                value.set.Add(abilities[index]);
            return value;
        }

        byte[] forward = TreeSerializer.Write(Fill(0, 1, 2));

        Assert.Equal(forward, TreeSerializer.Write(Fill(2, 1, 0)));
        Assert.Equal(forward, TreeSerializer.Write(Fill(1, 2, 0)));
        Assert.Equal(3, TreeSerializer.Read<TreeAbilitySet>(forward, TreeLoadMode.Strict).set.Count);
    }

    [Fact]
    public void References_ASetPutsObjectsWrittenBeforeItFirstInIdOrder()
    {
        var first = new TreeDash { distance = 1f };
        var second = new TreeDash { distance = 2f };
        var value = new TreeAbilitySet { owned = { second, first } };
        value.set.Add(first);
        value.set.Add(new TreeDash { distance = 3f });
        value.set.Add(second);

        Dictionary<string, object> table = TreeSerializer.WriteTable(value);

        // `owned` is written first, so `second` is id 1 and `first` id 2.
        Assert.Equal(
            new List<object>
            {
                Ref(1),
                Ref(2),
                new Dictionary<string, object>
                {
                    ["$id"] = 3L,
                    ["$type"] = DashType,
                    ["distance"] = 3.0,
                },
            },
            table["set"]
        );
    }

    private static Dictionary<string, object> Object(long id, string type) => new() { ["$id"] = id, ["$type"] = type };

    private static Dictionary<string, object> Ref(long id) => new() { ["$ref"] = id };

    [Fact]
    public void WriteDataAsset_WritesTypeKeyAndPicksRuntimeTypeCodec()
    {
        AcaciaDataAsset baseTyped = new TreeSpellBook
        {
            spell = new TreeFlameBolt { power = 9 },
            backup = new TreeFlameBolt { power = 4 },
        };

        Dictionary<string, object> table = TreeSerializer.WriteDataAsset(baseTyped);

        Assert.Equal(
            new Dictionary<string, object> { ["type"] = "Acacia.Engine.Tests.TreeFlameBolt", ["power"] = 9L },
            table["spell"]
        );
        Assert.Equal(
            new Dictionary<string, object> { ["type"] = "Acacia.Engine.Tests.TreeFlameBolt", ["power"] = 4L },
            table["backup"]
        );

        TreeSpellBook roundTripped = null!;
        TreeSerializer.ReadDataAsset(ref roundTripped, table);
        Assert.Equal(9, Assert.IsType<TreeFlameBolt>(roundTripped.spell).power);
        Assert.Equal(4, Assert.IsType<TreeFlameBolt>(roundTripped.backup).power);
    }

    [Fact]
    public void WriteDataAsset_RefusesSharedReferenceAndNamesField()
    {
        var shared = new TreeFlameBolt { power = 7 };
        AcaciaDataAsset baseTyped = new TreeSpellBook { backup = shared, spell = shared };

        var error = Assert.Throws<TreeValueException>(() => TreeSerializer.WriteDataAsset(baseTyped));

        // Fields write in key order (`backup`, then `spell`), so `spell` is the shared occurrence.
        Assert.Equal("spell", error.Path);
        Assert.Contains("tree", error.Detail, StringComparison.OrdinalIgnoreCase);
    }
}
