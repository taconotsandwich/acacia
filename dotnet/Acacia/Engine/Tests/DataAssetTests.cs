using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public class DataAssetTests
{
    [Fact]
    public void AcaciaData_AssetId_DefaultsToEmpty()
    {
        // Concrete data types are source-generated and registered with DataBridge.
        // This test validates the base class contract.
        var data = new TestDataAsset();
        Assert.True(data.Id.IsEmpty);
    }

    [Fact]
    public void AcaciaData_AssetId_CanBeSet()
    {
        var id = AssetId.New();
        var data = new TestDataAsset();
        data.Id = id;
        Assert.Equal(id, data.Id);
    }

    [Fact]
    public void DataBridge_GetCached_ReturnsNull_WhenEmpty()
    {
        DataBridge.ClearCache();
        Assert.Null(DataBridge.GetCached(AssetId.New()));
    }

    [Fact]
    public void Assets_Load_CachedDataAsset_ReturnsManagedAsset()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        var toml = "type = \"InputSettings\"\nlog_capacity = 44";
        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));

        using var handle = Assets.Load(AssetRef<InputSettings>.From(id));

        Assert.True(handle.IsLoaded);
        Assert.True(handle.IsDone);
        Assert.Equal(44, handle.Asset.log_capacity);
        Assert.True(Assets.TryGetLoaded(AssetRef<InputSettings>.From(id), out var cached));
        Assert.Same(handle.Asset, cached);
        Assert.Same(handle.Asset, awaiterResult(handle));

        static InputSettings awaiterResult(AssetHandle<InputSettings> h) =>
            h.Ready.GetAwaiter().GetResult();
    }

    [Fact]
    public void TomlReader_RoundTrip_PopulateFields()
    {
        var toml = "type = \"TestDataAsset\"\nDamage = 25.0\nLevel = 3\nName = \"Sword\"";
        var (typeName, fields) = TomlReader.Parse(toml);

        Assert.Equal("TestDataAsset", typeName);

        var instance = new TestDataAsset();
        if (fields.TryGetValue("Damage", out var d)) instance.Damage = Convert.ToSingle(d);
        if (fields.TryGetValue("Level", out var l)) instance.Level = Convert.ToInt32(l);
        if (fields.TryGetValue("Name", out var n)) instance.Name = Convert.ToString(n) ?? "";

        Assert.Equal(25.0f, instance.Damage);
        Assert.Equal(3, instance.Level);
        Assert.Equal("Sword", instance.Name);
    }

    [Fact]
    public void TomlReader_RejectsMalformedRuntimeDataShapes()
    {
        Assert.Throws<FormatException>(() => TomlReader.Parse("type = \"A\"\ntype = \"B\""));
        Assert.Throws<FormatException>(() => TomlReader.Parse("type = \"A\"\nDamage = 1\nDamage = 2"));
        Assert.Throws<FormatException>(() => TomlReader.Parse("type = \"A\" extra"));
        Assert.Throws<FormatException>(() => TomlReader.Parse("type = \"A\"\nvalues = [1,,2]"));
        Assert.Throws<FormatException>(() => TomlReader.Parse("type = \"A\"\nvalue = NaN"));
        Assert.Throws<FormatException>(() => DataValueReader.ToVector3(new List<object> { 1L, 2L }));
        Assert.Throws<FormatException>(() => DataValueReader.ToStringArray(new List<object> { 1L }));
    }

    [Theory]
    [InlineData("Common", "Negative", "Large", HarvestedRarity.Common,
        HarvestedSigned.Negative, HarvestedWide.Large)]
    [InlineData("Epic", "Positive", "Small", HarvestedRarity.Epic,
        HarvestedSigned.Positive, HarvestedWide.Small)]
    public void Load_HarvestedEnumNames_BindsTheirDeclaredValues(
        string rarity, string signed, string wide,
        HarvestedRarity expectedRarity, HarvestedSigned expectedSigned,
        HarvestedWide expectedWide)
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        var toml = "type = \"EnumDataAsset\"\n" +
            $"rarity = \"{rarity}\"\nsigned = \"{signed}\"\nwide = \"{wide}\"\n";

        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));
        var asset = Assert.IsType<EnumDataAsset>(DataBridge.GetCached(id));

        Assert.Equal(expectedRarity, asset.rarity);
        Assert.Equal(expectedSigned, asset.signed);
        Assert.Equal(expectedWide, asset.wide);
    }

    // ---- Nested [table] binding (finding #36) ----

    [Fact]
    public void Load_NestedTable_BindsChildClassField()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        var toml =
            "type = \"NestedDataAsset\"\n" +
            "name = \"root\"\n" +
            "[atlas]\n" +
            "columns = 4\n" +
            "rows = 8\n" +
            "uv_inset = 0.0078\n";
        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));

        using var handle = Assets.Load(AssetRef<NestedDataAsset>.From(id));
        var asset = handle.Asset;

        Assert.Equal("root", asset.name);
        Assert.NotNull(asset.atlas);
        Assert.Equal(4, asset.atlas!.columns);
        Assert.Equal(8, asset.atlas.rows);
        Assert.Equal(0.0078f, asset.atlas.uv_inset);
    }

    [Fact]
    public void Load_ArrayOfTables_BindsListOfChildClasses()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        var toml =
            "type = \"NestedDataAsset\"\n" +
            "name = \"world\"\n" +
            "[[blocks]]\n" +
            "id = 1\n" +
            "label = \"Grass\"\n" +
            "[[blocks]]\n" +
            "id = 2\n" +
            "label = \"Dirt\"\n";
        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));

        using var handle = Assets.Load(AssetRef<NestedDataAsset>.From(id));
        var asset = handle.Asset;

        Assert.NotNull(asset.blocks);
        Assert.Equal(2, asset.blocks!.Count);
        Assert.Equal(1, asset.blocks[0].id);
        Assert.Equal("Grass", asset.blocks[0].label);
        Assert.Equal(2, asset.blocks[1].id);
        Assert.Equal("Dirt", asset.blocks[1].label);
    }

    [Fact]
    public void Load_MixedFlatAndNested_BindsAll()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        var toml =
            "type = \"NestedDataAsset\"\n" +
            "name = \"mixed\"\n" +
            "weights = [1.0, 2.0, 3.0]\n" +
            "[atlas]\n" +
            "columns = 2\n" +
            "rows = 2\n" +
            "uv_inset = 0.01\n" +
            "[[blocks]]\n" +
            "id = 7\n" +
            "label = \"Log\"\n";
        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));

        using var handle = Assets.Load(AssetRef<NestedDataAsset>.From(id));
        var asset = handle.Asset;

        Assert.Equal("mixed", asset.name);
        Assert.Equal(new[] { 1.0f, 2.0f, 3.0f }, asset.weights);
        Assert.Equal(2, asset.atlas!.columns);
        Assert.Single(asset.blocks!);
        Assert.Equal(7, asset.blocks![0].id);
        Assert.Equal("Log", asset.blocks[0].label);
    }

    [Fact]
    public void Load_TableArrayElement_BoundToFixedArrayField()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        var toml =
            "type = \"NestedArrayDataAsset\"\n" +
            "[[ores]]\n" +
            "block = 6\n" +
            "veins = 2\n" +
            "[[ores]]\n" +
            "block = 9\n" +
            "veins = 1\n";
        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));

        using var handle = Assets.Load(AssetRef<NestedArrayDataAsset>.From(id));
        var asset = handle.Asset;

        Assert.NotNull(asset.ores);
        Assert.Equal(2, asset.ores!.Length);
        Assert.Equal(6, asset.ores[0].block);
        Assert.Equal(2, asset.ores[0].veins);
        Assert.Equal(9, asset.ores[1].block);
    }

    [Fact]
    public void Load_UnknownNestedField_ThrowsLoudly()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        // `bogus` is not a field on AtlasGrid -> loud error from RequireKnownTableKeys, no silent skip.
        var toml =
            "type = \"NestedDataAsset\"\n" +
            "[atlas]\n" +
            "columns = 4\n" +
            "bogus = 3\n";
        Assert.Throws<FormatException>(() =>
            DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));
    }

    [Fact]
    public void Load_ScalarWhereTableExpected_ThrowsLoudly()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        // `atlas` authored as a scalar, not a [table] -> loud error from ToTable.
        var toml =
            "type = \"NestedDataAsset\"\n" +
            "atlas = 5\n";
        Assert.Throws<FormatException>(() =>
            DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));
    }

    // ---- Native-serde data types must pass through the managed pre-cache without aborting ----

    [Fact]
    public void Load_InputActionMapAsset_DoesNotAbortPreCacheChain()
    {
        // InputActionMapAsset carries dotted-table headers, per-action `type` keys inside tables,
        // and a composite [parts] sub-table under an [[bindings]] array-of-tables. Its real schema
        // is parsed natively (the managed class binds no fields); the managed pre-cache must only
        // parse-and-no-op without throwing, so the native acacia_data_load gate (result == 0) does
        // not skip the input-interning step. A throw here returns -2 from InvokeLoadDataAsset and
        // the runtime never interns the action paths -> every action resolves invalid and the game
        // crashes in interactive mode (api_findings #49). Mirrors blockfood gameplay.acaciadata.
        DataBridge.ClearCache();
        var id = AssetId.New();
        var toml =
            "type = \"InputActionMapAsset\"\n" +
            "[maps.Gameplay.actions.Move]\n" +
            "type = \"Vector2\"\n" +
            "[[maps.Gameplay.actions.Move.bindings]]\n" +
            "composite = \"Directions\"\n[maps.Gameplay.actions.Move.bindings.parts]\nup = \"Keyboard/KeyW\"\ndown = \"Keyboard/KeyS\"\nleft = \"Keyboard/KeyA\"\nright = \"Keyboard/KeyD\"\n" +
            "[maps.Gameplay.actions.Ascend]\n" +
            "type = \"Axis\"\n" +
            "[[maps.Gameplay.actions.Ascend.bindings]]\n" +
            "composite = \"TwoKey\"\n" +
            "[maps.Gameplay.actions.Ascend.bindings.parts]\n" +
            "positive = \"Keyboard/Space\"\n" +
            "negative = \"Keyboard/ShiftLeft\"\n" +
            "[maps.Gameplay.actions.Jump]\n" +
            "type = \"Button\"\n" +
            "[[maps.Gameplay.actions.Jump.bindings]]\n" +
            "path = \"Keyboard/Space\"\n";

        // 0 == managed parse + create + populate succeeded; the native loader proceeds to intern.
        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));
        Assert.IsType<InputActionMapAsset>(DataBridge.GetCached(id));
    }
}

// Test-only concrete AcaciaData subclass. The source generator runs against the test assembly
// (the SourceGenerator project is referenced as an Analyzer), so this gets registered with a
// generated Populate just like a game data class.
public class TestDataAsset : AcaciaData
{
    public float Damage = 10.0f;
    public int Level = 1;
    public string Name = "Default";
}

// A data asset with a nested [table] field and an [[array-of-tables]] field, exercising the
// generated nested-binding path (finding #36).
public class NestedDataAsset : AcaciaData
{
    public string name = "";
    public float[] weights = Array.Empty<float>();
    public AtlasGrid? atlas;
    public List<BlockRecord>? blocks;
}

public class AtlasGrid
{
    public int columns = 1;
    public int rows = 1;
    public float uv_inset;
}

public class BlockRecord
{
    public int id;
    public string label = "";
}

// A data asset whose array-of-tables binds to a fixed array field (not a List).
public class NestedArrayDataAsset : AcaciaData
{
    public OreRule[]? ores;
}

public class OreRule
{
    public int block;
    public int veins;
}

public enum HarvestedRarity { Common = 4, Rare = 16, Epic = 64 }
public enum HarvestedSigned : long { Negative = -9000000000, Positive = 9000000000 }
public enum HarvestedWide : ulong { Small = 1, Large = 18000000000000000000 }

public class EnumDataAsset : AcaciaData
{
    public HarvestedRarity rarity;
    public HarvestedSigned signed;
    public HarvestedWide wide;
}
