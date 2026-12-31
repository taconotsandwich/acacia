namespace Acacia.Testing;

/// <summary>
/// A game that a test starts beside its own: a whole process of the project's game, which the test
/// reaches only through what it publishes and prints.
/// </summary>
public sealed record TestInstanceSpec
{
    /// <summary>
    /// The name no other running game of the test has: lowercase ASCII letters, digits and <c>-</c>.
    /// </summary>
    public required string Name { get; init; }
    public TestInstanceRole Role { get; init; } = TestInstanceRole.Client;

    /// <summary>
    /// The project-relative path of the world the game starts in, or null for the startup world of the
    /// project.
    /// </summary>
    public string? Fixture { get; init; }

    /// <summary>The launch values the game starts with, by launch key.</summary>
    public IReadOnlyDictionary<string, string> LaunchValues { get; init; } = new Dictionary<string, string>();

    /// <summary><c>Headless</c> or <c>Windowed</c>. A server is headless whatever this says.</summary>
    public TestPresentation Presentation { get; init; } = TestPresentation.Headless;

    /// <summary>A headless server named <paramref name="name"/>, in the startup world of the project.</summary>
    public static TestInstanceSpec Server(string name) => new() { Name = name, Role = TestInstanceRole.Server };

    /// <summary>A headless client named <paramref name="name"/>, in the startup world of the project.</summary>
    public static TestInstanceSpec Client(string name) => new() { Name = name, Role = TestInstanceRole.Client };
}
