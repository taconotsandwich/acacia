using Acacia.Engine.Zones;
using Xunit;

namespace Acacia.Engine.Tests;

[CollectionDefinition("ZoneNative", DisableParallelization = true)]
public sealed class ZoneNativeCollectionDefinition { }

public sealed partial class ZoneOverrideRuntimeTests
{
    internal static void WithTestWorld(Action action)
    {
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action();
        }
        finally
        {
            ZoneDeclarations.ClearDeclarations();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
