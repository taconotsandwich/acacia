using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// An authored asset reference is an asset id. The editor's unset forms, an absent
/// key or the empty string, load as the empty ref; anything else is an error.
/// </summary>
public class DataValueReaderAssetRefTests
{
    private const string Icon = "3f2a8c1e-5b7d-4e9a-a1c2-6d8e0f4b7a95";

    [Fact]
    public void ToAssetRef_ReadsAnAssetIdOrTheEmptyString()
    {
        Assert.Equal(
            AssetRef<TextureAsset>.From(AssetId.Parse(Icon)),
            DataValueReader.ToAssetRef<TextureAsset>(Icon));
        Assert.Equal(AssetRef<TextureAsset>.Empty, DataValueReader.ToAssetRef<TextureAsset>(""));
    }

    [Theory]
    [InlineData("Textures/icon.png", "found the string 'Textures/icon.png'")]
    [InlineData(" ", "found the string ' '")]
    [InlineData("00000000-0000-0000-0000-000000000000", "found the string '00000000")]
    [InlineData(5L, "found the integer 5")]
    public void ToAssetRef_RejectsAnythingElse(object value, string found)
    {
        var error = Assert.Throws<FormatException>(() => DataValueReader.ToAssetRef<TextureAsset>(value));

        Assert.Contains("Expected an asset id, " + found, error.Message);
    }

    [Theory]
    [InlineData("icon = \"" + Icon + "\"\n", Icon)]
    [InlineData("icon = \"\"\n", "")]
    [InlineData("", "")]
    public void Load_AssetRef_ReadsTheIdOrTheUnsetForm(string line, string expected)
    {
        DataBridge.ClearCache();
        var id = AssetId.New();

        Assert.Equal(0, DataBridge.CacheDataAsset(id, TestDataPayload.Encode("type = \"AssetRefDataAsset\"\n" + line)));

        var asset = Assert.IsType<AssetRefDataAsset>(DataBridge.GetCached(id));
        Assert.Equal(expected, asset.icon.Id.ToString());
    }

    [Fact]
    public void Load_MalformedAssetRef_ThrowsLoudly()
    {
        DataBridge.ClearCache();
        var toml = "type = \"AssetRefDataAsset\"\nicon = \"Textures/icon.png\"\n";

        var error = Assert.Throws<TreeValueException>(
            () => DataBridge.CacheDataAsset(AssetId.New(), TestDataPayload.Encode(toml)));

        Assert.Equal("icon: Expected an asset id, found the string 'Textures/icon.png'.", error.Message);
    }
}

public class AssetRefDataAsset : AcaciaDataAsset
{
    public AssetRef<TextureAsset> icon;
}
