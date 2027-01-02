using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A data file names its type by a short name alone, so the bridge cannot tell two
/// types under one name apart. Each test registers under a name no real type uses.
/// </summary>
public sealed class DataBridgeRegistrationTests
{
    [Fact]
    public void TwoTypesUnderOneShortName_AreRefusedNamingBoth()
    {
        const string name = "ShortNameCollisionProbe";
        Register(0x5EED_0000_0000_0001UL, name, typeof(TestDataAsset), static () => new TestDataAsset());

        var error = Assert.Throws<InvalidOperationException>(() =>
            Register(0x5EED_0000_0000_0002UL, name, typeof(EnumDataAsset), static () => new EnumDataAsset())
        );

        Assert.Contains($"'{typeof(TestDataAsset).FullName}'", error.Message);
        Assert.Contains($"'{typeof(EnumDataAsset).FullName}'", error.Message);
        Assert.Contains($"'{name}'", error.Message);

        // The refused type takes nothing over: a file of that name still builds the first.
        AssetId id = AssetId.New();
        Assert.Equal(0, DataBridge.CacheDataAsset(id, TimelineAuthoredDocuments.Bake($"type = \"{name}\"")));
        Assert.IsType<TestDataAsset>(DataBridge.GetCached(id));
    }

    [Fact]
    public void OneTypeRegisteredAgain_IsAccepted()
    {
        const string name = "RepeatedRegistrationProbe";
        Register(0x5EED_0000_0000_0003UL, name, typeof(TestDataAsset), static () => new TestDataAsset());
        Register(0x5EED_0000_0000_0003UL, name, typeof(TestDataAsset), static () => new TestDataAsset());
    }

    private static void Register(ulong typeId, string name, Type dataType, Func<AcaciaDataAsset> create) =>
        DataBridge.RegisterDataType(typeId, name, dataType, create, static (_, _) => { });
}
