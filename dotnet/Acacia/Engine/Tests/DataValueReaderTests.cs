using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The data reader converts authored values by the rule every other reader of
/// them follows: the editor inspector, the native editor host and the Rust
/// acaciadata importer.
/// </summary>
public class DataValueReaderTests
{
    [Fact]
    public void ToQuaternion_NormalisesLikeTheImporter()
    {
        Assert.Equal(Quaternion.Identity, DataValueReader.ToQuaternion(new List<object> { 0L, 0L, 0L, 2.0 }));
    }

    [Theory]
    [InlineData(0.0, 0.0)]
    [InlineData(1e-4, 0.0)]
    [InlineData(1e30, 1.0)]
    public void ToQuaternion_RejectsAZeroOrOverflowingRotation(double x, double w)
    {
        var error = Assert.Throws<FormatException>(() =>
            DataValueReader.ToQuaternion(new List<object> { x, 0.0, 0.0, w })
        );

        Assert.Contains("must be a non-zero quaternion with a finite length", error.Message);
    }

    public static TheoryData<object> AuthoredModeOnDemand => new() { "OnDemand", "on_demand", 2L };

    [Theory]
    [MemberData(nameof(AuthoredModeOnDemand))]
    public void ToEnum_AcceptsTheNameItsSnakeCaseOrTheDeclaredValue(object value)
    {
        Assert.Equal(AuthoredMode.OnDemand, DataValueReader.ToEnum<AuthoredMode>(value));
    }

    public static TheoryData<object, string> NotAnAuthoredMode =>
        new()
        {
            { "ondemand", "'ondemand' is not a AuthoredMode member" },
            { "ON_DEMAND", "'ON_DEMAND' is not a AuthoredMode member" },
            { "2", "'2' is not a AuthoredMode member" },
            { "OnDemand, Always", "'OnDemand, Always' is not a AuthoredMode member" },
            { 3L, "3 is not a declared AuthoredMode value" },
            { 2.0, "found the number 2" },
            { true, "found true" },
        };

    [Theory]
    [MemberData(nameof(NotAnAuthoredMode))]
    public void ToEnum_RejectsAnythingElse(object value, string message)
    {
        FormatException error = Assert.ThrowsAny<FormatException>(() => DataValueReader.ToEnum<AuthoredMode>(value));

        Assert.Contains(message, error.Message);
        // Text that names no member is the one failure an IUpgradable type leaves for Upgrade.
        Assert.Equal(value is string, error is UnknownEnumNameException);
    }

    [Fact]
    public void Load_UndefinedEnumValue_ThrowsLoudly()
    {
        DataBridge.ClearCache();
        var toml = "type = \"EnumDataAsset\"\nrarity = 5\n";

        var error = Assert.Throws<TreeValueException>(() =>
            DataBridge.CacheDataAsset(AssetId.New(), TestDataPayload.Encode(toml))
        );

        Assert.Equal("rarity: 5 is not a declared HarvestedRarity value.", error.Message);
    }
}
