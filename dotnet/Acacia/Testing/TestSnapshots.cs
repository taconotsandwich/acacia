using System.Runtime.CompilerServices;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Testing;

public sealed class TestSnapshots
{
    private readonly Action<JsonElement> _enqueue;

    internal TestSnapshots(Action<JsonElement> enqueue) => _enqueue = enqueue;

    public void CaptureFrame(string name, [CallerFilePath] string file = "", [CallerLineNumber] int line = 0) =>
        ImageCommand(name, null, file, line);

    public void MatchFrame(
        string name,
        byte channelDelta = 0,
        double changedPixelRatio = 0,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    )
    {
        if (!double.IsFinite(changedPixelRatio) || changedPixelRatio < 0 || changedPixelRatio > 1)
            throw new ArgumentOutOfRangeException(nameof(changedPixelRatio));
        ImageCommand(
            name,
            new Dictionary<string, object?>
            {
                ["channel_delta"] = channelDelta,
                ["changed_pixel_ratio"] = changedPixelRatio,
            },
            file,
            line
        );
    }

    private void ImageCommand(string name, object? compare, string file, int line)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        _enqueue(
            TestCommandJson.Create(
                "capture_frame",
                ("name", name),
                ("compare", compare),
                ("source", new Dictionary<string, object?> { ["file"] = file, ["line"] = line })
            )
        );
    }

    public void Match<T>(
        string name,
        T selectedState,
        double absoluteTolerance = 0,
        double relativeTolerance = 0,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    ) => Enqueue(name, selectedState, absoluteTolerance, relativeTolerance, file, line);

    public void Match<T>(
        string name,
        T selectedState,
        JsonTypeInfo<T> typeInfo,
        double absoluteTolerance = 0,
        double relativeTolerance = 0,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    ) =>
        Enqueue(
            name,
            JsonSerializer.SerializeToElement(selectedState, typeInfo),
            absoluteTolerance,
            relativeTolerance,
            file,
            line
        );

    private void Enqueue(string name, object? value, double absolute, double relative, string file, int line)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        if (!double.IsFinite(absolute) || !double.IsFinite(relative) || absolute < 0 || relative < 0)
            throw new ArgumentOutOfRangeException(
                nameof(absolute),
                "Snapshot tolerances must be finite and nonnegative."
            );
        _enqueue(
            TestCommandJson.Create(
                "match_snapshot",
                ("name", name),
                ("value", value),
                ("tolerance", new Dictionary<string, object?> { ["absolute"] = absolute, ["relative"] = relative }),
                ("source", new Dictionary<string, object?> { ["file"] = file, ["line"] = line })
            )
        );
    }
}
