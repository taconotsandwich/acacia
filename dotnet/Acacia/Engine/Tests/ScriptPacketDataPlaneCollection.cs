using Xunit;

namespace Acacia.Engine.Tests;

[CollectionDefinition(Name, DisableParallelization = true)]
public sealed class ScriptPacketDataPlaneCollection
{
    public const string Name = "Script packet data plane";
}
