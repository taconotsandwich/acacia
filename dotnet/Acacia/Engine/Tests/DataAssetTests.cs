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
        var toml = "type = \"InputSettings\"\ndefault_scheme = \"Gamepad\"\nlog_capacity = 44";
        Assert.Equal(0, DataBridge.CacheDataAsset(id, toml));

        using var handle = Assets.Load(AssetRef<InputSettings>.From(id));

        Assert.True(handle.IsLoaded);
        Assert.True(handle.IsDone);
        Assert.Equal("Gamepad", handle.Asset.default_scheme);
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
        Assert.Throws<FormatException>(() => TomlReader.ToVector3(new List<object> { 1L, 2L }));
        Assert.Throws<FormatException>(() => TomlReader.ToStringArray(new List<object> { 1L }));
    }
}

// Test-only concrete AcaciaData subclass (not source-generated in test project context)
public class TestDataAsset : AcaciaData
{
    public float Damage = 10.0f;
    public int Level = 1;
    public string Name = "Default";
}
