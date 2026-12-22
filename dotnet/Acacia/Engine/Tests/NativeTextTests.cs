using System.Runtime.InteropServices;
using System.Text;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class NativeTextTests
{
    [Fact]
    public void ReadOptional_ReadsTheWholeTextIntoABufferOfItsLength()
    {
        const string expected = "Zoë 木 🌳";

        Assert.Equal(expected, NativeText.ReadOptional(Export(expected), "Read failed"));
    }

    [Fact]
    public void ReadOptional_TellsNoTextFromEmptyText()
    {
        Assert.Null(NativeText.ReadOptional(static (_, _) => -1, "Read failed"));
        Assert.Equal(string.Empty, NativeText.ReadOptional(static (_, _) => 0, "Read failed"));
    }

    [Fact]
    public void ReadOptional_ReturnsNullWhenTheTextIsGoneAtTheSecondRead()
    {
        Assert.Null(NativeText.ReadOptional(static (_, capacity) => capacity == 0 ? 3 : -1, "Read failed"));
    }

    [Fact]
    public void ReadOptional_ThrowsTheFailureWhenEitherReadFails()
    {
        if (!NativeLastErrorAvailable())
            return;
        NativeMethods.acacia_error_clear();

        var first = Assert.Throws<InvalidOperationException>(() =>
            NativeText.ReadOptional(static (_, _) => int.MinValue, "Read failed")
        );
        Assert.Equal("Read failed", first.Message);
        var second = Assert.Throws<InvalidOperationException>(() =>
            NativeText.ReadOptional(static (_, capacity) => capacity == 0 ? 3 : int.MinValue, "Read failed")
        );
        Assert.Equal("Read failed", second.Message);
    }

    [Theory]
    [InlineData(2)]
    [InlineData(4)]
    public void ReadOptional_ThrowsWhenTheSecondReadReportsAnotherLength(int secondLength)
    {
        if (!NativeLastErrorAvailable())
            return;
        NativeMethods.acacia_error_clear();

        var error = Assert.Throws<InvalidOperationException>(() =>
            NativeText.ReadOptional((_, capacity) => capacity == 0 ? 3 : secondLength, "Read failed")
        );
        Assert.Equal("Read failed: the text's length changed between two reads", error.Message);
    }

    [Fact]
    public void AssetCatalogReads_NameTheAssetAndTheNativeCauseWhenTheCallFails()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "asset.catalog",
                "acacia_asset_type_name_ref",
                "acacia_asset_path_ref",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;
        var id = AssetId.New();
        string expected = $"Asset catalog string lookup failed for '{id}' (no world pointer set)";

        Assert.Equal(expected, Assert.Throws<InvalidOperationException>(() => Assets.GetCatalogType(id)).Message);
        Assert.Equal(expected, Assert.Throws<InvalidOperationException>(() => Assets.GetPath(id)).Message);
    }

    /// <summary>An export holding <paramref name="text"/>, which writes only into a buffer that holds it all.</summary>
    private static Func<IntPtr, int, int> Export(string text)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        return (buffer, capacity) =>
        {
            if (capacity >= bytes.Length)
                Marshal.Copy(bytes, 0, buffer, bytes.Length);
            return bytes.Length;
        };
    }

    private static bool NativeLastErrorAvailable() =>
        NativeFfiFixture.IsAvailable("native.last-error", "acacia_error_get_last", "acacia_error_clear");
}
