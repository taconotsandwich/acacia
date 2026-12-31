namespace Acacia.Testing;

public sealed record TestOptions
{
    public string Fixture { get; init; } = "";
    public TestHost Host { get; init; } = TestHost.App;

    /// <summary>The play plan of <c>*.acaprj</c> whose other games run beside the test, or empty.</summary>
    public string Plan { get; init; } = "";

    /// <summary>The instance of <see cref="Plan"/> the test takes the place of, or empty.</summary>
    public string Instance { get; init; } = "";
    public TestPresentation Presentation { get; init; } = TestPresentation.Headless;
    public string[] Requires { get; init; } = [];
    public string[] Tags { get; init; } = [];
    public double FrameDelta { get; init; } = 1.0 / 60.0;
    public double? FixedDelta { get; init; }
    public int MaxFrames { get; init; } = 600;
    public int TimeoutMilliseconds { get; init; } = 30_000;

    /// <summary>How many games the test may have started and not stopped at one time.</summary>
    public int MaxInstances { get; init; } = 8;

    internal void Validate()
    {
        if (!Enum.IsDefined(Host) || !Enum.IsDefined(Presentation))
            throw new ArgumentOutOfRangeException(nameof(Host), "Unknown test host or presentation.");
        if (
            !double.IsFinite(FrameDelta)
            || FrameDelta < 0.00001
            || FrameDelta > 0.1
            || FixedDelta is { } fixedDelta
                && (!double.IsFinite(fixedDelta) || fixedDelta < 0.00001 || fixedDelta > 0.1)
        )
            throw new ArgumentOutOfRangeException(
                nameof(FrameDelta),
                "Test clock deltas must be between 0.00001 and 0.1 seconds."
            );
        if (MaxFrames < 1 || TimeoutMilliseconds < 1)
            throw new ArgumentOutOfRangeException(nameof(MaxFrames), "Test budgets must be positive.");
        ArgumentOutOfRangeException.ThrowIfNegative(MaxInstances);
        if (
            Requires is null
            || Tags is null
            || Requires.Any(string.IsNullOrWhiteSpace)
            || Tags.Any(string.IsNullOrWhiteSpace)
        )
            throw new ArgumentException("Test capability and tag names must be nonempty.");
        if (string.IsNullOrEmpty(Plan) != string.IsNullOrEmpty(Instance))
            throw new ArgumentException(
                "A test takes the place of one game of a plan: set both Plan and Instance, or neither "
                    + $"(Plan \"{Plan}\", Instance \"{Instance}\")."
            );
    }
}
