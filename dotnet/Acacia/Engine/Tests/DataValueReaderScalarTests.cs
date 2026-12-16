using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Generated data-asset code reads scalars through the strict readers: an integer
/// field never takes text or a fraction, a float stays finite, and a bool or a
/// string takes only its own kind.
/// </summary>
public class DataValueReaderScalarTests
{
    [Fact]
    public void Scalars_ReadTheirOwnKindInRange()
    {
        Assert.Equal(7, DataValueReader.ToInt32(7L));
        Assert.Equal(-9000000000L, DataValueReader.ToInt64(-9000000000L));
        Assert.Equal((byte)255, DataValueReader.ToByte(255L));
        Assert.Equal(2f, DataValueReader.ToSingle(2L));
        Assert.Equal(0.5f, DataValueReader.ToSingle(0.5));
        Assert.Equal(0.25, DataValueReader.ToDouble(0.25));
        Assert.True(DataValueReader.ToBoolean(true));
        Assert.Equal("", DataValueReader.ToString(""));
    }

    [Fact]
    public void Scalars_RejectTextFractionsOverflowAndOtherKinds()
    {
        AssertRejected(() => DataValueReader.ToInt32(3.7), "Expected an integer, found the number 3.7.");
        AssertRejected(() => DataValueReader.ToInt32("1"), "Expected an integer, found the string '1'.");
        AssertRejected(() => DataValueReader.ToInt32(3000000000L), "Expected an integer in Int32 range");
        AssertRejected(() => DataValueReader.ToInt64(1.0), "Expected an integer, found the number 1.");
        AssertRejected(
            () => DataValueReader.ToByte(256L),
            "Expected an integer in Byte range (0 to 255), found the integer 256."
        );
        AssertRejected(() => DataValueReader.ToByte(-1L), "Expected an integer in Byte range");
        AssertRejected(() => DataValueReader.ToSingle("1.5"), "Expected a number, found the string '1.5'.");
        AssertRejected(
            () => DataValueReader.ToSingle(1e39),
            "Expected a number in Single range, found the number 1E+39."
        );
        AssertRejected(() => DataValueReader.ToDouble(double.NaN), "Expected a finite number, found the number NaN.");
        AssertRejected(() => DataValueReader.ToDouble(double.NegativeInfinity), "Expected a finite number");
        AssertRejected(() => DataValueReader.ToBoolean(1L), "Expected true or false, found the integer 1.");
        AssertRejected(() => DataValueReader.ToBoolean("true"), "Expected true or false, found the string 'true'.");
        AssertRejected(() => DataValueReader.ToString(1L), "Expected a string, found the integer 1.");
    }

    [Theory]
    [InlineData("level = 3.7", "level: Expected an integer, found the number 3.7.")]
    [InlineData("level = \"1\"", "level: Expected an integer, found the string '1'.")]
    [InlineData("damage = \"1.5\"", "damage: Expected a number, found the string '1.5'.")]
    [InlineData("damage = 1e39", "damage: Expected a number in Single range")]
    [InlineData("name = 5", "name: Expected a string, found the integer 5.")]
    public void Load_ScalarOfTheWrongKind_ThrowsLoudly(string line, string message)
    {
        DataBridge.ClearCache();
        var toml = "type = \"TestDataAsset\"\n" + line + "\n";

        var error = Assert.Throws<TreeValueException>(() =>
            DataBridge.CacheDataAsset(AssetId.New(), TestDataPayload.Encode(toml))
        );

        Assert.StartsWith(message, error.Message, StringComparison.Ordinal);
    }

    private static void AssertRejected(Func<object> read, string message) =>
        Assert.Contains(message, Assert.Throws<FormatException>(read).Message);
}
