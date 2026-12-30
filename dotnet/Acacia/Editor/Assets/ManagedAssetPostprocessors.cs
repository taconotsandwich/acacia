using System.Text.Json;

namespace Acacia.Editor.Assets;

/// <summary>
/// The <see cref="AssetPostprocessor"/> subclasses of the loaded editor code,
/// in the order they run: <c>[ExecutionOrder]</c>, then the order the
/// generated tables list them in.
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
    /// Run every postprocessor with the changes the native editor sent, or
    /// only the one named by an optional <c>processor</c> field; returns the
    /// failures.
    /// </summary>
    public IReadOnlyList<string> Run(string changesJson)
    {
        using var document = JsonDocument.Parse(changesJson);
        var root = document.RootElement;
        if (root.ValueKind == JsonValueKind.Object)
        {
            if (
                !root.TryGetProperty("changes", out var changesElement)
                || changesElement.ValueKind != JsonValueKind.Array
            )
            {
                throw new InvalidOperationException(
                    "Asset postprocessor input must be a JSON array or an object with a 'changes' array."
                );
            }

            string? processor = null;
            if (
                root.TryGetProperty("processor", out var processorElement)
                && processorElement.ValueKind != JsonValueKind.Null
            )
            {
                if (processorElement.ValueKind != JsonValueKind.String)
                {
                    throw new ArgumentException("Asset postprocessor selector must be a string.");
                }

                processor = processorElement.GetString();
            }

            return Postprocess(AssetChangesJson.Changes(changesElement), processor);
        }

        return Postprocess(AssetChangesJson.Changes(root));
    }

    /// <summary>
    /// Run each <see cref="AssetPostprocessor.OnPostprocessAllAssets"/> in
    /// order, or only the one named by <paramref name="processor"/>. One that
    /// throws does not stop the rest; the result lists the failures.
    /// </summary>
    public IReadOnlyList<string> Postprocess(AssetChanges changes, string? processor = null)
    {
        var entries = processor is null
            ? _postprocessors
            : _postprocessors
                .Where(entry =>
                    string.Equals(
                        entry.PostprocessorType.FullName ?? entry.PostprocessorType.Name,
                        processor,
                        StringComparison.Ordinal
                    )
                )
                .ToArray();
        if (processor is not null && entries.Length == 0)
        {
            return new[] { $"Asset postprocessor {processor} was not found." };
        }

        var failures = new List<string>();
        foreach (var entry in entries)
        {
            try
            {
                entry.Create().OnPostprocessAllAssets(changes);
            }
            catch (Exception error)
            {
                failures.Add($"Asset postprocessor {entry.PostprocessorType.FullName} failed: {error.Message}");
            }
        }

        return failures;
    }
}
