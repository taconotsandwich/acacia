using System.Text.Json;
using Acacia.Editor.Build;

namespace Acacia.Editor;

/// <summary>
/// The <see cref="BuildProcessor"/> subclasses of the loaded editor code, in
/// the order they run: <c>[ExecutionOrder]</c>, then the order the generated
/// tables list them in, which is assembly reference order and then type full
/// name.
/// </summary>
internal sealed class ManagedBuildProcessors
{
    private readonly EditorBuildProcessorEntry[] _processors;

    public ManagedBuildProcessors(IEnumerable<EditorBuildProcessorEntry> entries)
    {
        _processors = entries.OrderBy(entry => entry.Order).ToArray();
    }

    public static ManagedBuildProcessors Empty { get; } = new(Array.Empty<EditorBuildProcessorEntry>());

    public IReadOnlyList<EditorBuildProcessorEntry> Entries => _processors;

    public IReadOnlyList<Type> Types => _processors.Select(entry => entry.ProcessorType).ToArray();

    /// <summary>
    /// Run one stage the native editor sent: <c>preprocess</c> with the build,
    /// or <c>postprocess</c> with its report. An optional <c>processor</c>
    /// type name runs only that processor. Returns the failures.
    /// </summary>
    public IReadOnlyList<string> Run(string stageJson)
    {
        using var document = JsonDocument.Parse(stageJson);
        var root = document.RootElement;
        string? processor = null;
        if (
            root.TryGetProperty("processor", out var processorElement)
            && processorElement.ValueKind != JsonValueKind.Null
        )
        {
            if (processorElement.ValueKind != JsonValueKind.String)
            {
                throw new ArgumentException("Build processor selector must be a string.");
            }

            processor = processorElement.GetString();
        }

        return root.GetProperty("stage").GetString() switch
        {
            "preprocess" => Preprocess(PlayerBuildJson.Profile(root.GetProperty("build")), processor) is { } failure
                ? new[] { failure }
                : Array.Empty<string>(),
            "postprocess" => Postprocess(PlayerBuildJson.Report(root.GetProperty("report")), processor),
            var stage => throw new ArgumentException($"Unknown build processor stage '{stage}'."),
        };
    }

    /// <summary>
    /// Run each <see cref="BuildProcessor.OnPreprocessBuild"/> in order, or
    /// only the one named by <paramref name="processor"/>. The first one that
    /// throws stops the rest and fails the build; the result says which and
    /// why, and is null when all ran.
    /// </summary>
    public string? Preprocess(BuildProfile profile, string? processor = null)
    {
        var entries = Select(processor);
        if (processor is not null && entries.Count == 0)
        {
            return $"Build preprocessor {processor} was not found.";
        }

        foreach (var entry in entries)
        {
            try
            {
                entry.Create().OnPreprocessBuild(profile);
            }
            catch (Exception error)
            {
                return $"Build preprocessor {entry.ProcessorType.FullName} failed: {error.Message}";
            }
        }

        return null;
    }

    /// <summary>
    /// Run every <see cref="BuildProcessor.OnPostprocessBuild"/> in order, or
    /// only the one named by <paramref name="processor"/>. The build is over,
    /// so one that throws does not stop the rest; the result lists the
    /// failures.
    /// </summary>
    public IReadOnlyList<string> Postprocess(BuildReport report, string? processor = null)
    {
        var entries = Select(processor);
        if (processor is not null && entries.Count == 0)
        {
            return new[] { $"Build postprocessor {processor} was not found." };
        }

        var failures = new List<string>();
        foreach (var entry in entries)
        {
            try
            {
                entry.Create().OnPostprocessBuild(report);
            }
            catch (Exception error)
            {
                failures.Add($"Build postprocessor {entry.ProcessorType.FullName} failed: {error.Message}");
            }
        }

        return failures;
    }

    private IReadOnlyList<EditorBuildProcessorEntry> Select(string? processor) =>
        processor is null
            ? _processors
            : _processors
                .Where(entry =>
                    string.Equals(
                        entry.ProcessorType.FullName ?? entry.ProcessorType.Name,
                        processor,
                        StringComparison.Ordinal
                    )
                )
                .ToArray();
}
