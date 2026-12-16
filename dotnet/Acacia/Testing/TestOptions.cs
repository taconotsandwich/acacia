namespace Acacia.Testing;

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
        if (
            Requires is null
            || Tags is null
            || Requires.Any(string.IsNullOrWhiteSpace)
            || Tags.Any(string.IsNullOrWhiteSpace)
        )
            throw new ArgumentException("Test capability and tag names must be nonempty.");
    }
}
