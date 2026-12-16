using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SerializationGoldenTests
{
    private static Dictionary<string, object> TreeNull() => Table(("$null", true));

    private static Dictionary<string, object> TreeRef(long id) => Table(("$ref", id));

    private static void AssertRewritesTo<T>(byte[] fixture, T value) =>
        Assert.Equal(Convert.ToHexString(fixture), Convert.ToHexString(TreeSerializer.Write(value)));
}
