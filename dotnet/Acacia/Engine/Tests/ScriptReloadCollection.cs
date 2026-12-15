using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>Tests that reset the process-wide script tracking and serializer modules.</summary>
[CollectionDefinition(Name, DisableParallelization = true)]
public sealed class ScriptReloadCollection
{
    public const string Name = "Script reload";
}
