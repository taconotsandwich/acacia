using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The tests that exchange script packets, the script harness among them. They run one at a
/// time, after every test that runs beside others.
/// </summary>
[CollectionDefinition(Name, DisableParallelization = true)]
public sealed class ScriptPacketDataPlaneCollection : ICollectionFixture<ScriptPacketDataPlaneCollection.FreshEpoch>
{
    public const string Name = "Script packet data plane";

    /// <summary>
    /// Forgets the storage epoch the tests before the collection left. <see cref="DetachedScripts"/>
    /// answers with epochs far above those of a native world, and an epoch that falls is fatal.
    /// </summary>
    public sealed class FreshEpoch
    {
        public FreshEpoch() => ScriptOwnerCache.EvictAll();
    }
}
