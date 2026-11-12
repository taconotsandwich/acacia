using System.Numerics;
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
        var error = Assert.Throws<FormatException>(
            () => DataValueReader.ToQuaternion(new List<object> { x, 0.0, 0.0, w }));

        Assert.Contains("must be a non-zero quaternion with a finite length", error.Message);
    }
}
