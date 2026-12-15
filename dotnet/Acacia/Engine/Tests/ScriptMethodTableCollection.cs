using Xunit;

namespace Acacia.Engine.Tests;

[CollectionDefinition(Name, DisableParallelization = true)]
public sealed class ScriptMethodTableCollection
{
    public const string Name = "Script method tables";
}
