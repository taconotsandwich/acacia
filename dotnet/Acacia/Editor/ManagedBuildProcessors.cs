using System.Text.Json;
using Acacia.Editor.Build;

namespace Acacia.Editor;

/// <summary>
/// The <see cref="BuildProcessor"/> subclasses of the loaded editor code, in
/// declaration order: <c>[ExecutionOrder]</c>, then the order the generated
/// tables list them in, which is assembly reference order and then type full
/// name. The native host loop drives execution order across providers and
/// selects one processor per call.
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
    /// Run one stage for the single processor named by the required
    /// <c>processor</c> field: <c>preprocess</c> with the build, or
    /// <c>postprocess</c> with its report. Returns the failure, if any.
    /// </summary>
    public IReadOnlyList<string> Run(string stageJson)
    {
        using var document = JsonDocument.Parse(stageJson);
        var root = document.RootElement;
        var stage = root.GetProperty("stage").GetString();
        if (stage is not ("preprocess" or "postprocess"))
        {
            throw new ArgumentException($"Unknown build processor stage '{stage}'.");
        }

        if (
            !root.TryGetProperty("processor", out var processorElement)
            || processorElement.ValueKind != JsonValueKind.String
        )
        {
            throw new ArgumentException("Build processor selector must be a string.");
        }

        var processor = processorElement.GetString();
        if (string.IsNullOrWhiteSpace(processor))
        {
            throw new ArgumentException("Build processor selector must not be empty.");
        }

        return stage switch
        {
            "preprocess" => Preprocess(PlayerBuildJson.Profile(root.GetProperty("build")), processor) is { } failure
                ? new[] { failure }
                : Array.Empty<string>(),
            _ => Postprocess(PlayerBuildJson.Report(root.GetProperty("report")), processor),
        };
    }

    /// <summary>
    /// Run <see cref="BuildProcessor.OnPreprocessBuild"/> on the single
    /// processor named by <paramref name="processor"/>; returns null on
    /// success or a formatted failure message.
    /// </summary>
    public string? Preprocess(BuildProfile profile, string processor)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(processor);
        var entry = Find(processor);
        if (entry is null)
        {
            return $"Build preprocessor {processor} was not found.";
        }

        try
        {
            entry.Create().CallPreprocessBuild(profile);
            return null;
        }
        catch (Exception error)
        {
            return $"Build preprocessor {entry.ProcessorType.FullName} failed: {error.Message}";
        }
    }

    /// <summary>
    /// Run <see cref="BuildProcessor.OnPostprocessBuild"/> on the single
    /// processor named by <paramref name="processor"/>; returns an empty list
    /// on success or the formatted failure message.
    /// </summary>
    public IReadOnlyList<string> Postprocess(BuildReport report, string processor)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(processor);
        var entry = Find(processor);
        if (entry is null)
        {
            return new[] { $"Build postprocessor {processor} was not found." };
        }

        try
        {
            entry.Create().CallPostprocessBuild(report);
            return Array.Empty<string>();
        }
        catch (Exception error)
        {
            return new[] { $"Build postprocessor {entry.ProcessorType.FullName} failed: {error.Message}" };
        }
    }

    private EditorBuildProcessorEntry? Find(string processor) =>
        _processors.FirstOrDefault(entry =>
            string.Equals(entry.ProcessorType.FullName ?? entry.ProcessorType.Name, processor, StringComparison.Ordinal)
        );
}
