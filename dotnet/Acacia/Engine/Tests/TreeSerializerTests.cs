using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The generated value-tree codecs: one write and one read per <c>[Serializable]</c> type
/// and data asset, dispatched by <see cref="TreeSerializer"/> without reflection.
/// </summary>
public partial class TreeSerializerTests
{
    private const string AssetId = "6f9619ff-8b86-d011-b42d-00cf4fc964ff";

    [Fact]
    public void Leaves_RoundTripThroughAval()
    {
        var source = new TreeLeafSet
        {
            flag = false,
            tiny = sbyte.MinValue,
            small = byte.MaxValue,
            shortValue = short.MinValue,
            ushortValue = ushort.MaxValue,
            count = int.MinValue,
            unsignedCount = uint.MaxValue,
            big = long.MaxValue,
            huge = ulong.MaxValue - 1,
            letter = 'x',
            speed = -0.25f,
            precise = Math.PI,
            title = "Inspécteur 世",
            damage = TreeDamage.Ice,
            id = new Guid("00112233-4455-6677-8899-aabbccddeeff"),
            v2 = new Vector2(-1f, 0.5f),
            v3 = new Vector3(4f, 5f, 6f),
            v4 = new Vector4(7f, 8f, 9f, 10f),
            rotation = new Quaternion(0f, 0f, 0.6f, 0.8f),
            matrix = Matrix4x4.CreateScale(2f) * Matrix4x4.CreateTranslation(1f, 2f, 3f),
            color = new Color(0.1f, 0.2f, 0.3f, 0.4f),
            color32 = new Color32(9, 8, 7, 6),
            rect = new Rect(-1f, -2f, 5f, 6f),
            rectInt = new RectInt(new Vector2Int(-3, 4), new Vector2Int(5, 6)),
            range = new RangeInt(-7, 8),
            v2i = new Vector2Int(int.MinValue, int.MaxValue),
            v3i = new Vector3Int(7, 8, -9),
            entity = DataValueReader.ToEntityRef(-5L),
            texture = AssetRef<TextureAsset>.Parse(AssetId),
            maybe = -9,
            present = null,
        };

        TreeLeafSet copy = TreeSerializer.Read<TreeLeafSet>(TreeSerializer.Write(source), TreeLoadMode.Strict);

        Assert.Equal(
            (
                source.flag,
                source.tiny,
                source.small,
                source.shortValue,
                source.ushortValue,
                source.count,
                source.unsignedCount
            ),
            (copy.flag, copy.tiny, copy.small, copy.shortValue, copy.ushortValue, copy.count, copy.unsignedCount)
        );
        Assert.Equal((source.big, source.huge, source.letter), (copy.big, copy.huge, copy.letter));
        Assert.Equal(
            (source.speed, source.precise, source.title, source.damage),
            (copy.speed, copy.precise, copy.title, copy.damage)
        );
        Assert.Equal(source.id, copy.id);
        Assert.Equal((source.v2, source.v3, source.v4), (copy.v2, copy.v3, copy.v4));
        Assert.Equal(Quaternion.Normalize(source.rotation), copy.rotation);
        Assert.Equal(source.matrix, copy.matrix);
        Assert.Equal((source.color, source.color32, source.rect), (copy.color, copy.color32, copy.rect));
        Assert.Equal(
            (source.rectInt, source.range, source.v2i, source.v3i),
            (copy.rectInt, copy.range, copy.v2i, copy.v3i)
        );
        Assert.Equal(source.entity, copy.entity);
        Assert.Equal(source.texture, copy.texture);
        Assert.Equal(-9, copy.maybe);
        Assert.Null(copy.present);
    }

    [Fact]
    public void Leaves_WriteTheTreeEncoding()
    {
        var source = new TreeLeafSet
        {
            title = null,
            maybe = null,
            present = 12,
            letter = 'q',
        };

        Dictionary<string, object> table = TreeSerializer.WriteTable(source);

        Assert.Equal(-1L, table["huge"]);
        Assert.Equal(4_000_000_000L, table["unsigned_count"]);
        Assert.Equal(1.5, table["speed"]);
        Assert.Equal("q", table["letter"]);
        Assert.Equal("Fire", table["damage"]);
        Assert.Equal("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0", table["id"]);
        Assert.Equal(string.Empty, table["texture"]);
        Assert.Equal(0L, table["entity"]);
        Assert.Equal(new List<object> { 1L, 2L, 3L, 4L }, table["color32"]);
        Assert.Equal(new List<object> { 1L, 2L, 3L, 4L }, table["rect_int"]);
        Assert.Equal(new List<object> { 0.0, 0.0, 0.0, 1.0 }, table["rotation"]);
        AssertNull(table["title"]);
        AssertNull(table["maybe"]);
        Assert.Equal(12L, table["present"]);
    }

    [Fact]
    public void Read_MissingKeysKeepTheInitializers()
    {
        TreeLeafSet copy = TreeSerializer.Read<TreeLeafSet>(
            BinaryValueWriter.EncodeTable(new Dictionary<string, object>()),
            TreeLoadMode.Strict
        );

        var fresh = new TreeLeafSet();
        Assert.Equal(
            (fresh.count, fresh.title, fresh.damage, fresh.present),
            (copy.count, copy.title, copy.damage, copy.present)
        );

        var target = new TreeHolder
        {
            stats = new TreeStats { health = 3, speed = 9f },
        };
        TreeSerializer.ReadInto(
            ref target,
            new Dictionary<string, object> { ["stats"] = new Dictionary<string, object> { ["speed"] = 2.0 } },
            TreeLoadMode.Strict
        );
        Assert.Equal(3, target.stats.health);
        Assert.Equal(2f, target.stats.speed);
    }

    [Fact]
    public void Write_FailsWithThePathOfAValueTheTreeCannotHold()
    {
        var holder = new TreeHolder { child = new TreeHolder { ratio = new TreeRange<float> { max = float.NaN } } };

        var error = Assert.Throws<TreeValueException>(() => TreeSerializer.Write(holder));

        Assert.Equal("child.ratio.max", error.Path);
        Assert.Contains("is not a finite number", error.Detail, StringComparison.Ordinal);
    }

    [Fact]
    public void Write_RejectsAQuaternionThatReadingCouldNotNormalise()
    {
        foreach (
            Quaternion rotation in new[] { new Quaternion(float.NaN, 0f, 0f, 1f), new Quaternion(0f, 0f, 0f, 1e-4f) }
        )
        {
            var error = Assert.Throws<TreeValueException>(() =>
                TreeSerializer.Write(new TreeLeafSet { rotation = rotation })
            );

            Assert.Equal("rotation", error.Path);
            Assert.Contains(
                "must be a non-zero quaternion with a finite length",
                error.Detail,
                StringComparison.Ordinal
            );
        }
    }

    [Fact]
    public void Write_RejectsAnEnumValueThatIsNotDeclared()
    {
        var error = Assert.Throws<TreeValueException>(() =>
            TreeSerializer.Write(new TreeLeafSet { damage = (TreeDamage)2 })
        );

        Assert.Equal("damage", error.Path);
    }

    [Fact]
    public void Write_StopsAByValueCycle()
    {
        var holder = new TreeHolder();
        holder.child = holder;

        var error = Assert.Throws<TreeValueException>(() => TreeSerializer.Write(holder));

        Assert.Contains("deeper than 64 levels", error.Detail, StringComparison.Ordinal);
        Assert.StartsWith("child.child.child", error.Path, StringComparison.Ordinal);
    }

    [Fact]
    public void Strict_AnUnknownKeyIsAnErrorWithItsPath()
    {
        var table = new Dictionary<string, object>
        {
            ["secret"] = new Dictionary<string, object> { ["hidden"] = 4L, ["bogus"] = 1L },
        };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeHolder>(table, TreeLoadMode.Strict));

        Assert.Equal("secret.bogus", error.Path);
        Assert.Equal("secret.bogus: unknown key.", error.Message);
    }

    [Fact]
    public void Lenient_AnUnknownKeyIsDropped()
    {
        var table = new Dictionary<string, object>
        {
            ["bogus"] = "x",
            ["secret"] = new Dictionary<string, object> { ["hidden"] = 4L, ["bogus"] = 1L },
        };

        TreeHolder holder = Read<TreeHolder>(table, TreeLoadMode.Lenient);

        Assert.Equal(4, holder.secret.Hidden);
    }

    [Fact]
    public void Strict_AnUnknownEnumInsideAListNamesItsPath()
    {
        var error = Assert.Throws<TreeValueException>(() =>
            Read<TreeCollections>(ActionsWithBadEnum(), TreeLoadMode.Strict)
        );

        Assert.Equal("actions[2].damage_type", error.Path);
        Assert.StartsWith("actions[2].damage_type: ", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Lenient_AnUnknownEnumKeepsTheFieldValue()
    {
        TreeCollections collections = Read<TreeCollections>(ActionsWithBadEnum(), TreeLoadMode.Lenient);

        Assert.Equal(3, collections.actions.Count);
        Assert.Equal(TreeDamage.Blunt, collections.actions[2].damageType);
        Assert.Equal(9, collections.actions[2].power);
    }

    [Fact]
    public void Strict_AWrongValueTypeNamesItsPath()
    {
        var error = Assert.Throws<TreeValueException>(() =>
            Read<TreeLeafSet>(new Dictionary<string, object> { ["count"] = "seven" }, TreeLoadMode.Strict)
        );

        Assert.Equal("count", error.Path);
        Assert.Equal("count: Expected an integer, found the string 'seven'.", error.Message);
    }

    [Fact]
    public void Lenient_AWrongValueTypeKeepsTheFieldValue()
    {
        var table = new Dictionary<string, object>
        {
            ["count"] = "seven",
            ["small"] = 300L,
            ["flag"] = false,
        };

        TreeLeafSet leaves = Read<TreeLeafSet>(table, TreeLoadMode.Lenient);

        Assert.Equal(7, leaves.count);
        Assert.Equal(200, leaves.small);
        Assert.False(leaves.flag);
    }

    [Fact]
    public void AVectorComponentOutOfSingleRangeIsAValueError()
    {
        var table = new Dictionary<string, object>
        {
            ["v2"] = new List<object> { 1.0, 1e39 },
        };

        var error = Assert.Throws<TreeValueException>(() => Read<TreeLeafSet>(table, TreeLoadMode.Strict));
        TreeLeafSet leaves = Read<TreeLeafSet>(table, TreeLoadMode.Lenient);

        Assert.Equal("v2", error.Path);
        Assert.Equal("Array item y must be a finite number in Single range.", error.Detail);
        Assert.Equal(new Vector2(1f, 2f), leaves.v2);
    }

    [Fact]
    public void Read_ANullTableClearsAReference()
    {
        TreeLeafSet leaves = Read<TreeLeafSet>(
            new Dictionary<string, object> { ["title"] = Null(), ["present"] = Null() },
            TreeLoadMode.Strict
        );

        Assert.Null(leaves.title);
        Assert.Null(leaves.present);
    }

    [Fact]
    public void PrivateSerializeFieldsAndClosedGenericsRoundTrip()
    {
        var source = new TreeHolder
        {
            span = new TreeRange<int>
            {
                min = -1,
                max = 9,
                Step = 2,
            },
            ratio = new TreeRange<float>
            {
                min = 0.5f,
                max = 1.5f,
                Step = 0.25f,
            },
            child = new TreeHolder(),
        };
        source.secret.Hidden = 42;
        source.secret.note = "kept";

        Dictionary<string, object> table = TreeSerializer.WriteTable(source);
        TreeHolder copy = Read<TreeHolder>(table, TreeLoadMode.Strict);

        Assert.Equal(
            new Dictionary<string, object>
            {
                ["max"] = 9L,
                ["min"] = -1L,
                ["step"] = 2L,
            },
            table["span"]
        );
        Assert.Equal((-1, 9, 2), (copy.span.min, copy.span.max, copy.span.Step));
        Assert.Equal((0.5f, 1.5f, 0.25f), (copy.ratio.min, copy.ratio.max, copy.ratio.Step));
        Assert.Equal((42, "kept"), (copy.secret.Hidden, copy.secret.note));
        Assert.NotNull(copy.child);
        Assert.Null(copy.child.child);
    }

    [Fact]
    public void ADataAssetHasACodec()
    {
        Assert.True(TreeSerializer.CanSerialize<TestDataAsset>());

        TestDataAsset asset = Read<TestDataAsset>(
            new Dictionary<string, object> { ["level"] = 3L },
            TreeLoadMode.Strict
        );

        Assert.Equal((3, 10f, "Default"), (asset.Level, asset.Damage, asset.Name));
    }

    [Fact]
    public void ATypeWithoutACodecIsRejected()
    {
        Assert.False(TreeSerializer.CanSerialize<TreeBlink>());

        var error = Assert.Throws<InvalidOperationException>(() => TreeSerializer.Write(new TreeBlink()));

        Assert.Contains(
            "No tree codec is registered for 'Acacia.Engine.Tests.TreeBlink'",
            error.Message,
            StringComparison.Ordinal
        );
    }

    private static Dictionary<string, object> ActionsWithBadEnum() =>
        new()
        {
            ["actions"] = new List<object>
            {
                new Dictionary<string, object> { ["name"] = "jab" },
                new Dictionary<string, object> { ["damage_type"] = "Fire" },
                new Dictionary<string, object> { ["damage_type"] = "Lightning", ["power"] = 9L },
            },
        };
}
