using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The value-tree encoding, pinned as C#-written <c>AVAL</c> under <c>aval/tree/</c>.
/// Each fixture is what a generated codec writes; it reads back to a value that writes
/// the same bytes again. The <c>.invalid</c> fixtures are trees a Strict read rejects
/// with the field path.
/// </summary>
public partial class SerializationGoldenTests
{
    private const string TreeTextureId = "6f9619ff-8b86-d011-b42d-00cf4fc964ff";

    [Fact]
    public void TreeLeaves_MatchTheFixture()
    {
        var source = new TreeLeafSet
        {
            tiny = sbyte.MinValue,
            small = byte.MaxValue,
            shortValue = short.MinValue,
            ushortValue = ushort.MaxValue,
            count = int.MinValue,
            unsignedCount = uint.MaxValue,
            big = long.MaxValue,
            huge = ulong.MaxValue - 1,
            letter = 'é',
            speed = -0.25f,
            title = "Inspécteur 世",
            damage = TreeDamage.Ice,
            id = new Guid("00112233-4455-6677-8899-aabbccddeeff"),
            v2 = new Vector2(-1f, 0.5f),
            rotation = new Quaternion(0.5f, 0.5f, 0.5f, 0.5f),
            matrix = Matrix4x4.CreateScale(2f) * Matrix4x4.CreateTranslation(1f, 2f, 3f),
            color32 = new Color32(9, 8, 7, 6),
            rect = new Rect(-1f, -2f, 5f, 6f),
            v2i = new Vector2Int(int.MinValue, int.MaxValue),
            entity = DataValueReader.ToEntityRef(-5L),
            texture = AssetRef<TextureAsset>.Parse(TreeTextureId),
            maybe = null,
            present = 12,
        };

        byte[] fixture = SerializationFixtures.AssertBytes("aval/tree/leaves.aval", TreeSerializer.Write(source));

        Dictionary<string, object> table = BinaryValueReader.DecodeTable(fixture);
        Assert.Equal(-2L, table["huge"]);
        Assert.Equal("Ice", table["damage"]);
        Assert.Equal("é", table["letter"]);
        Assert.Equal("00112233-4455-6677-8899-aabbccddeeff", table["id"]);
        Assert.Equal(TreeTextureId, table["texture"]);
        Assert.Equal(-5L, table["entity"]);
        Assert.Equal(Items(0.5, 0.5, 0.5, 0.5), table["rotation"]);
        Assert.Equal(
            Items(2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 1.0, 2.0, 3.0, 1.0),
            table["matrix"]
        );
        Assert.Equal(Items(9L, 8L, 7L, 6L), table["color32"]);
        Assert.Equal(Items(-1.0, -2.0, 5.0, 6.0), table["rect"]);
        Assert.Equal(TreeNull(), table["maybe"]);
        Assert.Equal(12L, table["present"]);
        AssertRewritesTo(fixture, TreeSerializer.Read<TreeLeafSet>(fixture, TreeLoadMode.Strict));
    }

    [Fact]
    public void TreeCollections_MatchTheFixture()
    {
        var source = new TreeCollections
        {
            names = new List<string?> { "b", null, "a" },
            tags = new HashSet<string>(StringComparer.Ordinal) { "zeta", "beta", "Alpha" },
            numbers = new HashSet<int> { 10, -2, 7 },
            damages = new HashSet<TreeDamage> { TreeDamage.Ice, TreeDamage.Blunt, TreeDamage.Fire },
            costs = new Dictionary<string, int> { ["wood"] = 2, ["$gold"] = 5 },
            resist = new Dictionary<TreeDamage, float> { [TreeDamage.Ice] = 0.25f, [TreeDamage.Fire] = 0.5f },
            slots = new Dictionary<int, string>
            {
                [2] = "main",
                [10] = "back",
                [-1] = "off",
            },
            flags = new Dictionary<ulong, bool> { [ulong.MaxValue] = true },
            actions = new List<TreeAction>
            {
                new()
                {
                    name = "slash",
                    damageType = TreeDamage.Fire,
                    power = 3,
                },
            },
            optional = new TreeAction?[]
            {
                null,
                new() { name = "kick" },
            },
            stats = new Dictionary<string, TreeStats>
            {
                ["boss"] = new() { health = 900, speed = 0.5f },
            },
            maybes = new List<int?> { 1, null },
        };

        byte[] fixture = SerializationFixtures.AssertBytes("aval/tree/collections.aval", TreeSerializer.Write(source));

        Dictionary<string, object> table = BinaryValueReader.DecodeTable(fixture);
        Assert.Equal(Items("b", TreeNull(), "a"), table["names"]);
        Assert.Equal(Items("Alpha", "beta", "zeta"), table["tags"]);
        Assert.Equal(Items(-2L, 7L, 10L), table["numbers"]);
        Assert.Equal(Items("Blunt", "Fire", "Ice"), table["damages"]);
        Assert.Equal(Table(("$$gold", 5L), ("wood", 2L)), table["costs"]);
        Assert.Equal(Table(("Fire", 0.5), ("Ice", 0.25)), table["resist"]);
        Assert.Equal(Table(("-1", "off"), ("10", "back"), ("2", "main")), table["slots"]);
        Assert.Equal(Table(("18446744073709551615", true)), table["flags"]);
        Assert.Equal(Items(1L, TreeNull()), table["maybes"]);
        AssertRewritesTo(fixture, TreeSerializer.Read<TreeCollections>(fixture, TreeLoadMode.Strict));
    }

    [Fact]
    public void TreeReferences_MatchTheFixture()
    {
        var head = new TreeChain { label = "head" };
        var tail = new TreeChain { label = "tail", next = head };
        head.next = tail;
        var dash = new TreeDash { distance = 4f };
        var book = new TreeAbilityBook { first = head, second = dash };
        book.all.Add(null);
        book.all.Add(dash);
        book.all.Add(tail);
        book.named["$self"] = head;

        byte[] fixture = SerializationFixtures.AssertBytes("aval/tree/references.aval", TreeSerializer.Write(book));

        // Ids follow the write order, fields in key order: all, first, named, second.
        Dictionary<string, object> table = BinaryValueReader.DecodeTable(fixture);
        Dictionary<string, object> headTable = Table(
            ("$id", 3L),
            ("$type", "Acacia.Engine.Tests.TreeChain"),
            ("label", "head"),
            ("next", TreeRef(2))
        );
        Assert.Equal(
            Items(
                TreeNull(),
                Table(("$id", 1L), ("$type", "Acacia.Engine.Tests.TreeDash"), ("distance", 4.0)),
                Table(("$id", 2L), ("$type", "Acacia.Engine.Tests.TreeChain"), ("label", "tail"), ("next", headTable))
            ),
            table["all"]
        );
        Assert.Equal(TreeRef(3), table["first"]);
        Assert.Equal(Table(("$$self", TreeRef(3))), table["named"]);
        Assert.Equal(TreeRef(1), table["second"]);

        TreeAbilityBook copy = TreeSerializer.Read<TreeAbilityBook>(fixture, TreeLoadMode.Strict);
        var copyHead = Assert.IsType<TreeChain>(copy.first);
        Assert.Same(copyHead, Assert.IsType<TreeChain>(copyHead.next).next);
        Assert.Same(copy.second, copy.all[1]);
        Assert.Same(copyHead, copy.named["$self"]);
        AssertRewritesTo(fixture, copy);
    }

    [Fact]
    public void TreeReferenceSetCycle_MatchesTheFixture()
    {
        static TreeAbilitySet Linked(bool reversed)
        {
            var left = new TreeLink { label = "left" };
            var right = new TreeLink { label = "right" };
            var dash = new TreeDash { distance = 1f };
            left.links.Add(right);
            var value = new TreeAbilitySet();
            if (reversed)
            {
                right.links.Add(left);
                right.links.Add(dash);
                value.set.Add(left);
                value.set.Add(right);
            }
            else
            {
                right.links.Add(dash);
                right.links.Add(left);
                value.set.Add(right);
                value.set.Add(left);
            }

            return value;
        }

        byte[] fixture = SerializationFixtures.AssertBytes(
            "aval/tree/reference_set_cycle.aval",
            TreeSerializer.Write(Linked(reversed: false))
        );

        // Each element orders by the bytes it would write next, where an object the write is
        // inside of is a $ref: "left" sorts before "right", and inside "right" the written
        // "left" comes before the unwritten dash.
        const string linkType = "Acacia.Engine.Tests.TreeLink";
        Dictionary<string, object> table = BinaryValueReader.DecodeTable(fixture);
        Dictionary<string, object> right = Table(
            ("$id", 2L),
            ("$type", linkType),
            ("label", "right"),
            (
                "links",
                Items(TreeRef(1), Table(("$id", 3L), ("$type", "Acacia.Engine.Tests.TreeDash"), ("distance", 1.0)))
            )
        );
        Assert.Equal(
            Items(Table(("$id", 1L), ("$type", linkType), ("label", "left"), ("links", Items(right))), TreeRef(2)),
            table["set"]
        );
        AssertRewritesTo(fixture, Linked(reversed: true));

        TreeAbilitySet copy = TreeSerializer.Read<TreeAbilitySet>(fixture, TreeLoadMode.Strict);
        var copyLeft = Assert.IsType<TreeLink>(copy.set.First());
        var copyRight = Assert.IsType<TreeLink>(Assert.Single(copyLeft.links));
        Assert.Contains(copyLeft, copyRight.links);
        AssertRewritesTo(fixture, copy);
    }

    [Fact]
    public void TreeCallbacks_MatchTheFixture()
    {
        var inventory = new TreeInventory
        {
            items = new List<string> { "sword", "shield" },
        };

        byte[] fixture = SerializationFixtures.AssertBytes("aval/tree/callbacks.aval", TreeSerializer.Write(inventory));

        // OnBeforeSave ran before the fields were written, in the struct field as well.
        Assert.Equal(
            Table(("packed", "sword,shield"), ("tally", Table(("count", 1L)))),
            BinaryValueReader.DecodeTable(fixture)
        );
        TreeInventory copy = TreeSerializer.Read<TreeInventory>(fixture, TreeLoadMode.Strict);
        Assert.Equal(new[] { "sword", "shield" }, copy.items);
        Assert.True(copy.tally.loaded);
    }

    public static TheoryData<string, string, string> TreeInvalidCases =>
        new()
        {
            // Null is the one-key table; with another key it is an object whose `$null` is unknown.
            { "null_extra_key", "child.$null", "unknown key." },
            { "ref_unresolved", "first", "'$ref' 9 names no object in the tree." },
            {
                "ref_unknown_type",
                "first",
                "'Acacia.Engine.Tests.Missing' is not a known [Reference] implementation of 'Acacia.Engine.Tests."
                    + "ITreeAbility'."
            },
            { "ref_with_fields", "first", "A '$ref' table holds no other keys." },
            { "id_duplicate", "second", "'$id' 1 appears twice." },
            { "set_duplicate", "numbers[1]", "the element appears twice." },
            {
                "key_lone_dollar",
                "costs[\"$gold\"]",
                "Dictionary key '$gold' starts with a single '$', which is reserved."
            },
            {
                "key_not_canonical",
                "slots[\"+2\"]",
                "Dictionary key '+2' is not an integer in canonical decimal form."
            },
            { "key_duplicate_decoded", "resist[\"fire\"]", "the key appears twice." },
            { "enum_undeclared", "damage_type", "99 is not a declared TreeDamage value." },
            { "unknown_key", "bogus", "unknown key." },
        };

    [Theory]
    [MemberData(nameof(TreeInvalidCases))]
    public void TreeInvalid_StrictNamesTheFieldPath(string name, string path, string detail)
    {
        byte[] fixture = SerializationFixtures.AssertBytes(
            $"aval/tree/{name}.invalid.aval",
            BinaryValueWriter.EncodeTable(InvalidTree(name))
        );

        var error = Assert.Throws<TreeValueException>(() => ReadInvalidTree(name, fixture, TreeLoadMode.Strict));

        Assert.Equal((path, detail), (error.Path, error.Detail));
    }

    [Fact]
    public void TreeInvalid_LenientKeepsWhatItCanRead()
    {
        var unresolved = (TreeAbilityBook)ReadInvalidTree(
            "ref_unresolved",
            Fixture("ref_unresolved"),
            TreeLoadMode.Lenient
        );
        var unknown = (TreeAbilityBook)ReadInvalidTree(
            "ref_unknown_type",
            Fixture("ref_unknown_type"),
            TreeLoadMode.Lenient
        );
        var duplicate = (TreeCollections)ReadInvalidTree(
            "set_duplicate",
            Fixture("set_duplicate"),
            TreeLoadMode.Lenient
        );
        var undeclared = (TreeAction)ReadInvalidTree(
            "enum_undeclared",
            Fixture("enum_undeclared"),
            TreeLoadMode.Lenient
        );
        var unknownKey = (TreeAction)ReadInvalidTree("unknown_key", Fixture("unknown_key"), TreeLoadMode.Lenient);

        Assert.Null(unresolved.first);
        Assert.Null(unknown.first);
        Assert.Equal(new[] { -2, 7, 10 }, new TreeCollections().numbers.Order());
        Assert.Equal(new TreeCollections().numbers.Order(), duplicate.numbers.Order());
        Assert.Equal((TreeDamage.Blunt, 5), (undeclared.damageType, undeclared.power));
        Assert.Equal(("jab", 2), (unknownKey.name, unknownKey.power));

        static byte[] Fixture(string name) => SerializationFixtures.Read($"aval/tree/{name}.invalid.aval");
    }

    private static Dictionary<string, object> InvalidTree(string name) =>
        name switch
        {
            "null_extra_key" => Table(("child", Table(("$null", true), ("x", 1L)))),
            "ref_unresolved" => Table(("first", TreeRef(9))),
            "ref_unknown_type" => Table(("first", Table(("$id", 1L), ("$type", "Acacia.Engine.Tests.Missing")))),
            "ref_with_fields" => Table(("first", Table(("$ref", 1L), ("distance", 1.0)))),
            "id_duplicate" => Table(
                ("first", Table(("$id", 1L), ("$type", "Acacia.Engine.Tests.TreeDash"))),
                ("second", Table(("$id", 1L), ("$type", "Acacia.Engine.Tests.TreeDash")))
            ),
            "set_duplicate" => Table(("numbers", Items(1L, 1L))),
            "key_lone_dollar" => Table(("costs", Table(("$gold", 5L)))),
            "key_not_canonical" => Table(("slots", Table(("+2", "a")))),
            "key_duplicate_decoded" => Table(("resist", Table(("Fire", 0.5), ("fire", 0.25)))),
            "enum_undeclared" => Table(("damage_type", 99L), ("power", 5L)),
            "unknown_key" => Table(("bogus", 1L), ("name", "jab"), ("power", 2L)),
            _ => throw new ArgumentOutOfRangeException(nameof(name), name, null),
        };

    private static object ReadInvalidTree(string name, byte[] bytes, TreeLoadMode mode) =>
        name switch
        {
            "null_extra_key" => TreeSerializer.Read<TreeHolder>(bytes, mode),
            "ref_unresolved" or "ref_unknown_type" or "ref_with_fields" or "id_duplicate" =>
                TreeSerializer.Read<TreeAbilityBook>(bytes, mode),
            "set_duplicate" or "key_lone_dollar" or "key_not_canonical" or "key_duplicate_decoded" =>
                TreeSerializer.Read<TreeCollections>(bytes, mode),
            "enum_undeclared" or "unknown_key" => TreeSerializer.Read<TreeAction>(bytes, mode),
            _ => throw new ArgumentOutOfRangeException(nameof(name), name, null),
        };
}
