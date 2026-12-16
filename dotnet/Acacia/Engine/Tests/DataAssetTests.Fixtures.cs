using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Data-asset payloads pinned as C#-written <c>AVAL</c> under <c>aval/tree/</c>: the root
/// table is the asset's codec table plus its <c>type</c> key, and it loads Strict.
/// </summary>
public partial class DataAssetTests
{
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
            TestDataPayload.Encode("type = \"InputSettingsAsset\"\nlog_capacity = 44\nnative_only = true\n")
        );

        DataBridge.ClearCache();
        var id = AssetId.New();
        Assert.Equal(0, DataBridge.CacheDataAsset(id, fixture));

        Assert.Equal(44, Assert.IsType<InputSettingsAsset>(DataBridge.GetCached(id)).log_capacity);
    }
}
