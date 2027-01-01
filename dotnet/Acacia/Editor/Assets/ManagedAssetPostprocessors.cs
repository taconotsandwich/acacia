using System.Text.Json;

namespace Acacia.Editor.Assets;

/// <summary>
/// The <see cref="AssetPostprocessor"/> subclasses of the loaded editor code,
/// in declaration order: <c>[ExecutionOrder]</c>, then the order the
/// generated tables list them in. The native host loop drives execution order
/// across providers and selects one postprocessor per call.
/// </summary>
internal sealed class ManagedAssetPostprocessors
{
    private readonly EditorAssetPostprocessorEntry[] _postprocessors;

    public ManagedAssetPostprocessors(IEnumerable<EditorAssetPostprocessorEntry> entries)
    {
        _postprocessors = entries.OrderBy(entry => entry.Order).ToArray();
    }

    public static ManagedAssetPostprocessors Empty { get; } = new(Array.Empty<EditorAssetPostprocessorEntry>());

    public IReadOnlyList<EditorAssetPostprocessorEntry> Entries => _postprocessors;

    public IReadOnlyList<Type> Types => _postprocessors.Select(entry => entry.PostprocessorType).ToArray();

    /// <summary>
    /// Run the single postprocessor named by the required <c>processor</c>
    /// field with the <c>changes</c> array the native editor sent; returns the
    /// failure, if any.
    /// </summary>
    public IReadOnlyList<string> Run(string changesJson)
    {
        using var document = JsonDocument.Parse(changesJson);
        var root = document.RootElement;
        if (
            root.ValueKind != JsonValueKind.Object
            || !root.TryGetProperty("changes", out var changesElement)
            || changesElement.ValueKind != JsonValueKind.Array
        )
        {
            throw new InvalidOperationException(
                "Asset postprocessor input must be a JSON object with a 'changes' array."
            );
        }

        if (
            !root.TryGetProperty("processor", out var processorElement)
            || processorElement.ValueKind != JsonValueKind.String
        )
        {
            throw new ArgumentException("Asset postprocessor selector must be a string.");
        }

        var processor = processorElement.GetString();
        if (string.IsNullOrWhiteSpace(processor))
        {
            throw new ArgumentException("Asset postprocessor selector must not be empty.");
        }

        return Postprocess(AssetChangesJson.Changes(changesElement), processor);
    }

    /// <summary>
    /// Run <see cref="AssetPostprocessor.OnPostprocessAllAssets"/> on the
    /// single postprocessor named by <paramref name="processor"/>; returns an
    /// empty list on success or the formatted failure message.
    /// </summary>
    public IReadOnlyList<string> Postprocess(AssetChanges changes, string processor)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(processor);
        var entry = _postprocessors.FirstOrDefault(candidate =>
            string.Equals(
                candidate.PostprocessorType.FullName ?? candidate.PostprocessorType.Name,
                processor,
                StringComparison.Ordinal
            )
        );
        if (entry is null)
        {
            return new[] { $"Asset postprocessor {processor} was not found." };
        }

        try
        {
            entry.Create().CallPostprocessAllAssets(changes);
            return Array.Empty<string>();
        }
        catch (Exception error)
        {
            return new[] { $"Asset postprocessor {entry.PostprocessorType.FullName} failed: {error.Message}" };
        }
    }
}
