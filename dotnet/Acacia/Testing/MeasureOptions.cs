namespace Acacia.Testing;

public sealed record MeasureOptions
{
    public int WarmupFrames { get; init; } = 10;
    public int SampleFrames { get; init; } = 60;

    internal void Validate()
    {
        if (WarmupFrames < 0)
            throw new ArgumentOutOfRangeException(
                nameof(WarmupFrames),
                WarmupFrames,
                "WarmupFrames must be nonnegative."
            );
        if (SampleFrames < 1)
            throw new ArgumentOutOfRangeException(
                nameof(SampleFrames),
                SampleFrames,
                "SampleFrames must be greater than zero."
            );
    }

    internal Dictionary<string, object?> ToCommandObject() =>
        new(StringComparer.Ordinal) { ["warmup_frames"] = (uint)WarmupFrames, ["sample_frames"] = (uint)SampleFrames };
}
