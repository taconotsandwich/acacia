using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class TreeSerializerTests
{
    private static T Read<T>(Dictionary<string, object> table, TreeLoadMode mode) =>
        TreeSerializer.Read<T>(BinaryValueWriter.EncodeTable(table), mode);

    private static Dictionary<string, object> Null() => new() { ["$null"] = true };

    private static void AssertNull(object node) => Assert.Equal(Null(), node);
}
