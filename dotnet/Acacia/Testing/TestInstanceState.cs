namespace Acacia.Testing;

/// What a test knows of one game beside it.
internal sealed class TestInstanceState(TestInstanceRole role)
{
    internal TestInstanceRole Role { get; } = role;

    /// Whether it was started and the test has not stopped it.
    internal bool Running { get; set; } = true;
    internal Dictionary<string, string> LaunchValues { get; } = new(StringComparer.Ordinal);
    internal List<string> Logs { get; } = [];
}
