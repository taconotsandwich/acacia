using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>
/// Tests that bind the editor report sink, which the whole process shares,
/// run one at a time after the parallel tests, so no other test reports into
/// them.
/// </summary>
[CollectionDefinition(Name, DisableParallelization = true)]
public sealed class EditorReportsCollection
{
    public const string Name = "Editor reports";
}
