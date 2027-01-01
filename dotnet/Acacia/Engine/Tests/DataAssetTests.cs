using System.Runtime.InteropServices;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class DataAssetTests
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
        var toml = "type = \"acacia.input.inputsettings\"\nlog_capacity = 44";
        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));

        using var handle = Assets.Load(AssetRef<InputSettingsAsset>.From(id));

        Assert.True(handle.IsLoaded);
        Assert.True(handle.IsDone);
        Assert.Equal(44, handle.Asset.LogCapacity);
        Assert.True(Assets.TryGetLoaded(AssetRef<InputSettingsAsset>.From(id), out var cachedHandle));
        using (cachedHandle)
        {
            Assert.True(cachedHandle.IsLoaded);
            Assert.Same(handle.Asset, cachedHandle.Asset);
        }
        Assert.False(Assets.TryGetLoaded(AssetRef<InputSettingsAsset>.Empty, out _));
        Assert.False(Assets.TryGetLoaded(AssetRef<InputSettingsAsset>.From(AssetId.New()), out _));
        Assert.Same(handle.Asset, awaiterResult(handle));

        static InputSettingsAsset awaiterResult(AssetHandle<InputSettingsAsset> h) => h.Ready.GetAwaiter().GetResult();
    }

    [Fact]
    public void DataValueReader_RejectsMalformedRuntimeDataShapes()
    {
        Assert.Throws<FormatException>(() => DataValueReader.ToVector3(new List<object> { 1L, 2L }));
    }

    [Fact]
    public void ToVector3_FromArray()
    {
        var list = new List<object> { 1.0, 2.0, 3.0 };
        var v = DataValueReader.ToVector3(list);
        Assert.Equal(1.0f, v.X);
        Assert.Equal(2.0f, v.Y);
        Assert.Equal(3.0f, v.Z);
    }

    [Fact]
    public void ToQuaternion_FromArray()
    {
        var list = new List<object> { 0.0, 0.0, 0.0, 1.0 };
        var q = DataValueReader.ToQuaternion(list);
        Assert.Equal(0.0f, q.X);
        Assert.Equal(0.0f, q.Y);
        Assert.Equal(0.0f, q.Z);
        Assert.Equal(1.0f, q.W);
    }

    [Theory]
    [InlineData("Common", "Negative", "Large", HarvestedRarity.Common, HarvestedSigned.Negative, HarvestedWide.Large)]
    [InlineData("Epic", "Positive", "Small", HarvestedRarity.Epic, HarvestedSigned.Positive, HarvestedWide.Small)]
    public void Load_HarvestedEnumNames_BindsTheirDeclaredValues(
        string rarity,
        string signed,
        string wide,
        HarvestedRarity expectedRarity,
        HarvestedSigned expectedSigned,
        HarvestedWide expectedWide
    )
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        var toml = "type = \"EnumDataAsset\"\n" + $"rarity = \"{rarity}\"\nsigned = \"{signed}\"\nwide = \"{wide}\"\n";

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
            "type = \"NestedDataAsset\"\n"
            + "name = \"root\"\n"
            + "[atlas]\n"
            + "columns = 4\n"
            + "rows = 8\n"
            + "uv_inset = 0.0078\n";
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
            "type = \"NestedDataAsset\"\n"
            + "name = \"world\"\n"
            + "[[blocks]]\n"
            + "id = 1\n"
            + "label = \"Grass\"\n"
            + "[[blocks]]\n"
            + "id = 2\n"
            + "label = \"Dirt\"\n";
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
            "type = \"NestedDataAsset\"\n"
            + "name = \"mixed\"\n"
            + "weights = [1.0, 2.0, 3.0]\n"
            + "[atlas]\n"
            + "columns = 2\n"
            + "rows = 2\n"
            + "uv_inset = 0.01\n"
            + "[[blocks]]\n"
            + "id = 7\n"
            + "label = \"Log\"\n";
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
            "type = \"NestedArrayDataAsset\"\n"
            + "[[ores]]\n"
            + "block = 6\n"
            + "veins = 2\n"
            + "[[ores]]\n"
            + "block = 9\n"
            + "veins = 1\n";
        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));

        using var handle = Assets.Load(AssetRef<NestedArrayDataAsset>.From(id));
        var asset = handle.Asset;

        Assert.NotNull(asset.ores);
        Assert.Equal(2, asset.ores!.Length);
        Assert.Equal(6, asset.ores[0].block);
        Assert.Equal(2, asset.ores[0].veins);
        Assert.Equal(9, asset.ores[1].block);
    }

    [Theory]
    [InlineData("[atlas]\ncolumns = 4\nbogus = 3\n", "atlas.bogus", "unknown key.")]
    [InlineData("atlas = 5\n", "atlas", "Expected a table, found an integer.")]
    [InlineData(
        "[[blocks]]\nid = 1\n[[blocks]]\nid = \"two\"\n",
        "blocks[1].id",
        "Expected an integer, found the string 'two'."
    )]
    [InlineData("weights = [1.0, \"x\"]\n", "weights[1]", "Expected a number, found the string 'x'.")]
    [InlineData("bogus = 3\n", "bogus", "unknown key.")]
    public void Load_ABadValueNamesItsFieldPath(string body, string path, string detail)
    {
        DataBridge.ClearCache();
        var toml = "type = \"NestedDataAsset\"\n" + body;

        var error = Assert.Throws<TreeValueException>(() =>
            DataBridge.CacheDataAsset(AssetId.New(), TestDataPayload.Encode(toml))
        );

        Assert.Equal(path, error.Path);
        Assert.Equal(detail, error.Detail);
    }

    [Fact]
    public void InvokeLoadDataAsset_ReportsTheFieldPathToTheNativeCaller()
    {
        if (!NativeLoadErrorsAvailable())
            return;
        DataBridge.ClearCache();
        var id = AssetId.New();

        int status = InvokeLoad(id, "type = \"NestedDataAsset\"\n[[blocks]]\nid = 1.5\n");

        Assert.Equal(-2, status);
        Assert.Equal("blocks[0].id: Expected an integer, found the number 1.5.", NativeErrors.TakeLastError());
        Assert.Null(DataBridge.GetCached(id));
    }

    [Fact]
    public void InvokeLoadDataAsset_NamesATypeWithoutARegistration()
    {
        if (!NativeLoadErrorsAvailable())
            return;
        DataBridge.ClearCache();
        var id = AssetId.New();

        Assert.Equal(-1, InvokeLoad(id, "type = \"MissingDataAsset\"\n"));
        Assert.Equal("No managed data type 'MissingDataAsset' is registered.", NativeErrors.TakeLastError());
    }

    private static bool NativeLoadErrorsAvailable() =>
        NativeFfiFixture.IsAvailable(
            "data.load-error",
            "acacia_data_report_load_error",
            "acacia_error_get_last",
            "acacia_error_clear"
        );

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
            "type = \"acacia.input.inputactionmap\"\n"
            + "[maps.Gameplay.actions.Move]\n"
            + "type = \"Vector2\"\n"
            + "[[maps.Gameplay.actions.Move.bindings]]\n"
            + "composite = \"Directions\"\n[maps.Gameplay.actions.Move.bindings.parts]\nup = \"Keyboard/KeyW\"\ndown = "
            + "\"Keyboard/KeyS\"\nleft = \"Keyboard/KeyA\"\nright = \"Keyboard/KeyD\"\n"
            + "[maps.Gameplay.actions.Ascend]\n"
            + "type = \"Axis\"\n"
            + "[[maps.Gameplay.actions.Ascend.bindings]]\n"
            + "composite = \"TwoKey\"\n"
            + "[maps.Gameplay.actions.Ascend.bindings.parts]\n"
            + "positive = \"Keyboard/Space\"\n"
            + "negative = \"Keyboard/ShiftLeft\"\n"
            + "[maps.Gameplay.actions.Jump]\n"
            + "type = \"Button\"\n"
            + "[[maps.Gameplay.actions.Jump.bindings]]\n"
            + "path = \"Keyboard/Space\"\n";

        // 0 == managed parse + create + populate succeeded; the native loader proceeds to intern.
        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode(toml)));
        Assert.IsType<InputActionMapAsset>(DataBridge.GetCached(id));
    }

    private static int InvokeLoad(AssetId id, string toml)
    {
        byte[] name = System.Text.Encoding.UTF8.GetBytes(id.ToString());
        byte[] payload = TestDataPayload.Encode(toml);
        nint namePtr = Marshal.AllocHGlobal(name.Length);
        nint payloadPtr = Marshal.AllocHGlobal(payload.Length);
        try
        {
            Marshal.Copy(name, 0, namePtr, name.Length);
            Marshal.Copy(payload, 0, payloadPtr, payload.Length);
            return DataBridge.InvokeLoadDataAsset(namePtr, name.Length, typeId: 0, payloadPtr, payload.Length);
        }
        finally
        {
            Marshal.FreeHGlobal(payloadPtr);
            Marshal.FreeHGlobal(namePtr);
        }
    }

    // Data-asset payloads pinned as C#-written <c>AVAL</c> under <c>aval/tree/</c>: the root
    // table is the asset's codec table plus its <c>type</c> key, and it loads Strict.
    [Fact]
    public void Fixture_ADataAssetPayloadLoadsStrict()
    {
        var source = new NestedDataAsset
        {
            name = "grid",
            weights = new[] { 0.5f, 1f },
            atlas = new AtlasGrid
            {
                columns = 4,
                rows = 2,
                uv_inset = 0.125f,
            },
            blocks = new List<BlockRecord>
            {
                new() { id = 1, label = "dirt" },
                new() { id = 2, label = "stone" },
            },
        };
        Dictionary<string, object> root = TreeSerializer.WriteTable(source);
        root.Add("type", nameof(NestedDataAsset));

        byte[] fixture = SerializationFixtures.AssertBytes(
            "aval/tree/data_asset.aval",
            BinaryValueWriter.EncodeTable(root)
        );

        DataBridge.ClearCache();
        var id = AssetId.New();
        Assert.Equal(0, DataBridge.CacheDataAsset(id, fixture));
        var loaded = Assert.IsType<NestedDataAsset>(DataBridge.GetCached(id));
        Assert.Equal("grid", loaded.name);
        Assert.Equal(new[] { 0.5f, 1f }, loaded.weights);
        Assert.Equal((4, 2, 0.125f), (loaded.atlas!.columns, loaded.atlas.rows, loaded.atlas.uv_inset));
        Assert.Equal(new[] { (1, "dirt"), (2, "stone") }, loaded.blocks!.Select(block => (block.id, block.label)));
    }

    [Fact]
    public void Fixture_ADataAssetRejectsAnUnknownKey()
    {
        byte[] fixture = SerializationFixtures.AssertBytes(
            "aval/tree/data_asset_unknown_key.invalid.aval",
            TestDataPayload.Encode("type = \"NestedDataAsset\"\nname = \"grid\"\nnative_only = true\n")
        );

        DataBridge.ClearCache();
        var error = Assert.Throws<TreeValueException>(() => DataBridge.CacheDataAsset(AssetId.New(), fixture));

        Assert.Equal(("native_only", "unknown key."), (error.Path, error.Detail));
    }

    [Fact]
    public void Fixture_SettingsSharedWithNativeCodeSkipUnknownKeys()
    {
        byte[] fixture = SerializationFixtures.AssertBytes(
            "aval/tree/settings_unknown_key.aval",
            TestDataPayload.Encode("type = \"acacia.input.inputsettings\"\nlog_capacity = 44\nnative_only = true\n")
        );

        DataBridge.ClearCache();
        var id = AssetId.New();
        Assert.Equal(0, DataBridge.CacheDataAsset(id, fixture));

        Assert.Equal(44, Assert.IsType<InputSettingsAsset>(DataBridge.GetCached(id)).LogCapacity);
    }
}
