namespace Acacia.Testing;

[AttributeUsage(AttributeTargets.Method)]
public sealed class AcaciaTestAttribute : Attribute
{
    public string Fixture { get; set; } = "";
    public TestHost Host { get; set; } = TestHost.App;
    public TestPresentation Presentation { get; set; } = TestPresentation.Headless;
    public string[] Requires { get; set; } = [];
    public string[] Tags { get; set; } = [];
    public double FrameDelta { get; set; } = 1.0 / 60.0;
    // Zero leaves the project's authored fixed timestep unchanged.
    public double FixedDelta { get; set; }
    public int MaxFrames { get; set; } = 600;
    public int TimeoutMilliseconds { get; set; } = 30_000;
}

[AttributeUsage(AttributeTargets.Method, AllowMultiple = true)]
public sealed class TestCaseAttribute(params object?[] arguments) : Attribute
{
    public object?[] Arguments { get; } = arguments;
}

[AttributeUsage(AttributeTargets.Method)]
public sealed class BeforeEachAttribute : Attribute;

[AttributeUsage(AttributeTargets.Method)]
public sealed class AfterEachAttribute : Attribute;

[AttributeUsage(AttributeTargets.Method, AllowMultiple = true)]
public sealed class CoversAttribute(string contract) : Attribute
{
    public string Contract { get; } = contract;
}

public enum TestHost { App, Editor, Player }
public enum TestPresentation { Headless, Offscreen, Windowed }

public sealed record TestOptions
{
    public string Fixture { get; init; } = "";
    public TestHost Host { get; init; } = TestHost.App;
    public TestPresentation Presentation { get; init; } = TestPresentation.Headless;
    public string[] Requires { get; init; } = [];
    public string[] Tags { get; init; } = [];
    public double FrameDelta { get; init; } = 1.0 / 60.0;
    public double? FixedDelta { get; init; }
    public int MaxFrames { get; init; } = 600;
    public int TimeoutMilliseconds { get; init; } = 30_000;

    internal void Validate()
    {
        if (!Enum.IsDefined(Host) || !Enum.IsDefined(Presentation))
            throw new ArgumentOutOfRangeException(nameof(Host), "Unknown test host or presentation.");
        if (!double.IsFinite(FrameDelta) || FrameDelta < 0.00001 || FrameDelta > 0.1 ||
            FixedDelta is { } fixedDelta && (!double.IsFinite(fixedDelta) || fixedDelta < 0.00001 || fixedDelta > 0.1))
            throw new ArgumentOutOfRangeException(nameof(FrameDelta), "Test clock deltas must be between 0.00001 and 0.1 seconds.");
        if (MaxFrames < 1 || TimeoutMilliseconds < 1)
            throw new ArgumentOutOfRangeException(nameof(MaxFrames), "Test budgets must be positive.");
        if (Requires is null || Tags is null || Requires.Any(string.IsNullOrWhiteSpace) || Tags.Any(string.IsNullOrWhiteSpace))
            throw new ArgumentException("Test capability and tag names must be nonempty.");
    }
}

public sealed record TestDescriptor(
    string Id,
    string Name,
    string SourceFile,
    int SourceLine,
    TestOptions Options,
    string[] Covers,
    object?[] Parameters);

[AttributeUsage(AttributeTargets.Assembly)]
public sealed class TestModuleAttribute(Type moduleType) : Attribute
{
    public Type ModuleType { get; } = moduleType;
}
