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

    /// <summary>The seconds the clock moves each frame.</summary>
    public float FrameDelta { get; init; } = 1f / 60f;

    /// <summary>The seconds of one fixed tick. Null keeps the project's own.</summary>
    public float? FixedDelta { get; init; }

    /// <summary>The frames the test may run for.</summary>
    public int MaxFrames { get; init; } = 600;

    /// <summary>The milliseconds the test may run for.</summary>
    public int TimeoutMilliseconds { get; init; } = 30_000;

    /// <summary>How many games the test may have started and not stopped at one time.</summary>
    public int MaxInstances { get; init; } = 8;

    internal void Validate()
    {
        if (!Enum.IsDefined(Host) || !Enum.IsDefined(Presentation))
            throw new ArgumentOutOfRangeException(nameof(Host), "Unknown test host or presentation.");
        if (
            !float.IsFinite(FrameDelta)
            || FrameDelta < 0.00001f
            || FrameDelta > 0.1f
            || FixedDelta is { } fixedDelta
                && (!float.IsFinite(fixedDelta) || fixedDelta < 0.00001f || fixedDelta > 0.1f)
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
